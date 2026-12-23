//! Memoizing wrapper around a [`MeasureBackend`].
//!
//! `editor_state_to_layout_scene` rebuilds the layout scene whenever the
//! document is dirty, re-running the taffy flex solve — which calls
//! `MeasureBackend::measure` once per text leaf. Under the real skia shaper
//! (`SkiaMeasure`) each call builds and lays out a fresh `Paragraph`, the single
//! most expensive op in the layout pass. Text rarely changes between
//! reconversions (a drag / resize / colour edit leaves every string identical),
//! so memoizing on the full shaping input turns repeat measurements into hash
//! lookups. The results outlive individual passes, so the cache spans
//! reconversions, and one table serves every thread: a live MCP call lays out on
//! its connection's own short-lived thread, which would otherwise shape every
//! text of the page again (behind the process-wide font lock the painter needs
//! too) although the canvas has measured them all. The shaper itself is built
//! per thread, on the first miss.
//!
//! Measurement is a pure function of its inputs *for a fixed font set*, so
//! cached entries only go stale when the process-global font registry changes
//! (a runtime import/removal bumps [`jian_skia::font_generation`]). The table
//! watches that generation and drops every entry when it advances, so an
//! already-open document re-measures with the new faces; a result measured
//! across such a change is not kept. Within a generation it
//! only grows with the set of distinct (text, font, width) tuples in play and
//! is bounded by [`MAX_ENTRIES`].

use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use jian_core::layout::measure::{FontStyleKind, MeasureBackend, MeasureRequest, MeasureResult};

/// Cap on distinct cached measurements. Sized above the snapshot importer's
/// 40,000-node budget (a text-heavy web capture can carry tens of thousands
/// of distinct text leaves — at the old 8,192 such an import cleared the
/// cache mid-pass and re-measured at a near-0% hit rate); past this, drop the
/// whole cache rather than track LRU order — a full refill is one layout
/// pass, far cheaper than per-measure bookkeeping.
const MAX_ENTRIES: usize = 49_152;

/// Owned, hashable mirror of a `StyledRun`. `f32` fields are keyed by their bit
/// pattern (`to_bits`) since `f32` is not `Hash`/`Eq`; font sizes / spacings are
/// never `NaN` in practice, so distinct bit patterns map to distinct keys.
#[derive(PartialEq, Eq, Hash)]
struct RunKey {
    text: String,
    font_family: Option<String>,
    font_size_bits: u32,
    font_weight: u16,
    italic: bool,
    letter_spacing_bits: u32,
}

#[derive(PartialEq, Eq, Hash)]
struct MeasureKey {
    runs: Vec<RunKey>,
    line_height_bits: u32,
    max_width_bits: Option<u32>,
}

impl MeasureKey {
    fn from_request(req: &MeasureRequest<'_>) -> Self {
        let runs = req
            .runs
            .iter()
            .map(|run| RunKey {
                text: run.text.to_string(),
                font_family: run.font_family.map(str::to_string),
                font_size_bits: run.font_size.to_bits(),
                font_weight: run.font_weight,
                italic: matches!(run.font_style, FontStyleKind::Italic),
                letter_spacing_bits: run.letter_spacing.to_bits(),
            })
            .collect();
        MeasureKey {
            runs,
            line_height_bits: req.line_height.to_bits(),
            max_width_bits: req.max_width.map(f32::to_bits),
        }
    }
}

/// Results by request, for the font set of one generation.
#[derive(Default)]
struct Measured {
    generation: u64,
    results: HashMap<MeasureKey, MeasureResult>,
}

/// A table of results several threads' backends may share. They must measure
/// alike: the table cannot tell whose shaper answered.
#[derive(Clone, Default)]
pub struct SharedMeasures(Arc<RwLock<Measured>>);

impl SharedMeasures {
    /// The one table of this process's layout passes.
    pub fn of_process() -> Self {
        static TABLE: OnceLock<SharedMeasures> = OnceLock::new();
        TABLE.get_or_init(Self::default).clone()
    }

    fn get(&self, key: &MeasureKey, generation: u64) -> Option<MeasureResult> {
        let table = self.0.read().unwrap_or_else(PoisonError::into_inner);
        (table.generation == generation)
            .then(|| table.results.get(key).copied())
            .flatten()
    }

    /// Keep a result whose measuring began under `generation`.
    fn insert(&self, key: MeasureKey, result: MeasureResult, generation: u64) {
        let mut table = self.0.write().unwrap_or_else(PoisonError::into_inner);
        // Another thread already moved on to newer fonts.
        if table.generation > generation {
            return;
        }
        // A runtime font import/removal invalidates every memoized width.
        // Cheap bound otherwise: a runaway distinct-key set just resets (a
        // full refill is one layout pass) rather than paying LRU bookkeeping
        // on every measure.
        if table.generation < generation || table.results.len() >= MAX_ENTRIES {
            table.results.clear();
            table.generation = generation;
        }
        table.results.insert(key, result);
    }
}

/// Wraps a `MeasureBackend`, memoizing results keyed on the full shaping input.
pub struct CachingMeasureBackend {
    inner: OnceCell<Rc<dyn MeasureBackend>>,
    make_inner: Box<dyn Fn() -> Rc<dyn MeasureBackend>>,
    measured: SharedMeasures,
}

impl CachingMeasureBackend {
    /// `make_inner` runs at the first request `measured` cannot answer.
    pub fn new(
        make_inner: impl Fn() -> Rc<dyn MeasureBackend> + 'static,
        measured: SharedMeasures,
    ) -> Self {
        Self {
            inner: OnceCell::new(),
            make_inner: Box::new(make_inner),
            measured,
        }
    }

    fn inner(&self) -> &Rc<dyn MeasureBackend> {
        self.inner.get_or_init(|| (self.make_inner)())
    }
}

impl MeasureBackend for CachingMeasureBackend {
    fn measure(&self, req: &MeasureRequest<'_>) -> MeasureResult {
        // Read before measuring: fonts that change meanwhile advance it.
        let generation = crate::current_font_generation();
        let key = MeasureKey::from_request(req);
        if let Some(hit) = self.measured.get(&key, generation) {
            return hit;
        }
        let result = self.inner().measure(req);
        self.measured.insert(key, result, generation);
        result
    }

    // Preview's runtime relayouts when this advances (a font import while it
    // is open), so pass the inner backend's generation through.
    fn font_generation(&self) -> u64 {
        self.inner().font_generation()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    use jian_core::layout::measure::StyledRun;

    /// Records how many times the wrapped backend was actually invoked, and
    /// returns an input-derived result so pass-through is verifiable.
    struct CountingBackend {
        calls: Cell<usize>,
    }

    impl MeasureBackend for CountingBackend {
        fn measure(&self, req: &MeasureRequest<'_>) -> MeasureResult {
            self.calls.set(self.calls.get() + 1);
            let width: f32 = req.runs.iter().map(|r| r.text.len() as f32).sum();
            MeasureResult {
                width,
                height: 4.0,
                line_count: 1,
                baseline: 3.2,
            }
        }
    }

    /// A cache of its own around `counter`.
    fn caching(counter: &Rc<CountingBackend>) -> CachingMeasureBackend {
        let inner = counter.clone();
        CachingMeasureBackend::new(move || inner.clone(), SharedMeasures::default())
    }

    fn run(text: &str, size: f32, weight: u16) -> StyledRun<'_> {
        StyledRun {
            text,
            font_family: None,
            font_size: size,
            font_weight: weight,
            font_style: FontStyleKind::Normal,
            letter_spacing: 0.0,
        }
    }

    #[test]
    fn identical_requests_hit_the_cache() {
        let counter = Rc::new(CountingBackend {
            calls: Cell::new(0),
        });
        let backend = caching(&counter);

        let runs = [run("hello", 16.0, 400)];
        let req = MeasureRequest {
            runs: &runs,
            line_height: 0.0,
            max_width: None,
        };

        let first = backend.measure(&req);
        let second = backend.measure(&req);

        assert_eq!(
            counter.calls.get(),
            1,
            "second identical measure must hit the cache"
        );
        assert_eq!(first.width, second.width);
        assert_eq!(
            first.width, 5.0,
            "result must pass through from the inner backend"
        );
    }

    #[test]
    fn distinct_inputs_each_measure_once() {
        let counter = Rc::new(CountingBackend {
            calls: Cell::new(0),
        });
        let backend = caching(&counter);

        // Each axis that feeds shaping must produce a distinct cache key.
        let cases: &[(&str, f32, u16, f32, Option<f32>)] = &[
            ("hello", 16.0, 400, 0.0, None),
            ("world", 16.0, 400, 0.0, None),       // text differs
            ("hello", 18.0, 400, 0.0, None),       // size differs
            ("hello", 16.0, 700, 0.0, None),       // weight differs
            ("hello", 16.0, 400, 0.0, Some(80.0)), // max_width differs
            ("hello", 16.0, 400, 2.0, None),       // line_height differs
        ];
        for (text, size, weight, line_height, max_width) in cases {
            let runs = [run(text, *size, *weight)];
            let req = MeasureRequest {
                runs: &runs,
                line_height: *line_height,
                max_width: *max_width,
            };
            backend.measure(&req);
            // Re-measuring the same case must not add a call.
            backend.measure(&req);
        }

        assert_eq!(
            counter.calls.get(),
            cases.len(),
            "each distinct shaping input measures exactly once"
        );
    }

    fn request<'a>(runs: &'a [StyledRun<'a>]) -> MeasureRequest<'a> {
        MeasureRequest {
            runs,
            line_height: 0.0,
            max_width: None,
        }
    }

    #[test]
    fn threads_share_what_one_of_them_measured() {
        let measured = SharedMeasures::default();
        let here = CachingMeasureBackend::new(
            || {
                Rc::new(CountingBackend {
                    calls: Cell::new(0),
                })
            },
            measured.clone(),
        );
        let runs = [run("hello", 16.0, 400)];
        let first = here.measure(&request(&runs));
        let there = std::thread::spawn(move || {
            let backend =
                CachingMeasureBackend::new(|| panic!("no shaper for a known text"), measured);
            backend.measure(&request(&[run("hello", 16.0, 400)])).width
        });
        assert_eq!(there.join().expect("a hit"), first.width);
    }

    #[test]
    fn a_result_from_older_fonts_is_dropped() {
        let table = SharedMeasures::default();
        let result = MeasureResult {
            width: 1.0,
            height: 1.0,
            line_count: 1,
            baseline: 1.0,
        };
        let key = |text: &str| MeasureKey::from_request(&request(&[run(text, 16.0, 400)]));
        table.insert(key("a"), result, 3);
        assert!(table.get(&key("a"), 3).is_some());
        assert!(table.get(&key("a"), 4).is_none(), "newer fonts");
        // Measured before the import, arriving after it.
        table.insert(key("b"), result, 4);
        table.insert(key("c"), result, 3);
        assert!(table.get(&key("a"), 4).is_none());
        assert!(table.get(&key("b"), 4).is_some());
        assert!(table.get(&key("c"), 4).is_none());
        assert!(table.get(&key("c"), 3).is_none());
    }
}
