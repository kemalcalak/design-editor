//! The density the chrome code on this stack lays out for (#402).
//!
//! Panel geometry is dozens of small free functions shared by paint and
//! hit-test, all reading the same few sizes. Rather than thread the metrics
//! through each signature, the widget that owns the surface captures the
//! density from the editor state it is built from and enters it for the
//! length of every paint and hit-test call; the helpers below it read
//! [`metrics`]. Outside a scope they see the default density, so nothing
//! leaks between two surfaces, hosts or tests on one thread.

use std::cell::Cell;
use std::marker::PhantomData;

use de_editor_core::chrome_metrics::{ChromeDensity, ChromeMetrics};

thread_local! {
    static ACTIVE: Cell<ChromeDensity> = const { Cell::new(ChromeDensity::Compact) };
}

/// The sizes of the density in effect.
pub fn metrics() -> &'static ChromeMetrics {
    ACTIVE.get().metrics()
}

/// Lay out for `density` until the returned scope drops.
#[must_use = "the density applies only while the scope is alive"]
pub fn enter(density: ChromeDensity) -> DensityScope {
    DensityScope {
        previous: ACTIVE.replace(density),
        _this_thread: PhantomData,
    }
}

/// Restores the previous density on drop, so scopes nest.
pub struct DensityScope {
    previous: ChromeDensity,
    /// The restore must run on the thread that entered.
    _this_thread: PhantomData<*const ()>,
}

impl Drop for DensityScope {
    fn drop(&mut self) {
        ACTIVE.set(self.previous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_nest_and_end_at_the_default() {
        let default = ChromeDensity::default().metrics();
        assert_eq!(metrics(), default);
        {
            let _outer = enter(ChromeDensity::Comfortable);
            assert_eq!(metrics(), &ChromeMetrics::COMFORTABLE);
            {
                let _inner = enter(ChromeDensity::Compact);
                assert_eq!(metrics(), &ChromeMetrics::COMPACT);
            }
            assert_eq!(metrics(), &ChromeMetrics::COMFORTABLE);
        }
        assert_eq!(metrics(), default);
    }
}
