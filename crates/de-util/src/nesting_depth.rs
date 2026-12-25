//! How deep a document may nest (#464).
//!
//! Parsing, cloning, laying out, painting and dropping a node tree all
//! recurse, so the depth of a file decides how much stack the process
//! needs, and running out of it kills the process with any unsaved work.
//! The limit is one number, checked before the recursion starts.
//!
//! Measured stack per nested frame (arm64, `de-render-export` probe):
//! the typed parse takes 16 KiB in release and 106 KiB in a debug build, a
//! clone or layout pass 13 / 72 KiB, painting 2.4 / 7 KiB, a drop under
//! 0.5 KiB.

pub use crate::nesting_depth_error::NestingDepthError;

/// Deepest node nesting a document may have; a page's direct child is at
/// depth 1. Real designs nest tens of levels. At this depth the hungriest
/// release pass takes about 2 MiB, a quarter of the 8 MiB main thread.
pub const MAX_NODE_DEPTH: usize = 128;

/// Deepest `{` / `[` nesting a source may have before it is parsed at all.
/// A node level is two brackets (the node and its `children`) and the page
/// list around them four; the rest is room for what hangs off the deepest
/// node (paints, `descendants` overrides, events), so that everything a
/// write accepts by [`MAX_NODE_DEPTH`] opens again.
pub const MAX_JSON_DEPTH: usize = 4 + 2 * MAX_NODE_DEPTH + 256;

/// Stack for a thread that clones, lays out or paints whole documents. The
/// 2 MiB a spawned thread gets by default would leave no margin at
/// [`MAX_NODE_DEPTH`]. Reserved address space, not committed memory.
pub const DOCUMENT_STACK_BYTES: usize = 16 * 1024 * 1024;

/// Whether `level` levels of nodes fit a document.
pub fn check_node_depth(level: usize) -> Result<(), NestingDepthError> {
    if level > MAX_NODE_DEPTH {
        Err(NestingDepthError)
    } else {
        Ok(())
    }
}

/// The deepest bracket nesting of `src`, found without recursion or
/// allocation; an error as soon as it passes [`MAX_JSON_DEPTH`]. Brackets
/// inside strings do not count. Malformed JSON gets some depth too: the
/// parser reports it.
pub fn json_depth(src: &str) -> Result<usize, NestingDepthError> {
    match bracket_depth(src, MAX_JSON_DEPTH) {
        deepest if deepest > MAX_JSON_DEPTH => Err(NestingDepthError),
        deepest => Ok(deepest),
    }
}

/// [`json_depth`] without a limit, for comparing documents that pass it.
pub fn json_depth_unlimited(src: &str) -> usize {
    bracket_depth(src, usize::MAX)
}

/// The deepest bracket nesting of `src`; stops counting once past `limit`.
fn bracket_depth(src: &str, limit: usize) -> usize {
    let bytes = src.as_bytes();
    let (mut depth, mut deepest) = (0usize, 0usize);
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        at += 1;
        match byte {
            b'"' => at = string_end(bytes, at),
            b'{' | b'[' => {
                depth += 1;
                if depth > deepest {
                    deepest = depth;
                    if deepest > limit {
                        return deepest;
                    }
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

/// Index after the closing quote of the string whose content starts at
/// `at`. Steps over whole blocks without a quote or a backslash, because
/// most bytes of a large document are base64 images in one string each.
fn string_end(bytes: &[u8], mut at: usize) -> usize {
    const BLOCK: usize = 32;
    loop {
        while let Some(block) = bytes.get(at..at + BLOCK) {
            // No early exit inside a block, so the compiler vectorizes it.
            let stops = block
                .iter()
                .fold(false, |hit, b| hit | (*b == b'"') | (*b == b'\\'));
            if stops {
                break;
            }
            at += BLOCK;
        }
        loop {
            match bytes.get(at) {
                None => return bytes.len(),
                Some(b'"') => return at + 1,
                Some(b'\\') => {
                    at += 2;
                    break;
                }
                Some(_) => at += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deepest_bracket_counts_and_strings_do_not() {
        assert_eq!(json_depth(""), Ok(0));
        assert_eq!(json_depth(r#"{"a":[{"b":1}],"c":[[]]}"#), Ok(3));
        let long = "x".repeat(100);
        assert_eq!(json_depth(&format!(r#"["{long}[[[[{long}"]"#)), Ok(1));
        assert_eq!(json_depth(r#"["\"[[[", "\\", [1], "\\\"[["]"#), Ok(2));
    }

    #[test]
    fn unterminated_input_ends_the_scan() {
        assert_eq!(json_depth(r#"{"a"#), Ok(1));
        assert_eq!(json_depth("[\"abc\\"), Ok(1));
        assert_eq!(json_depth("]]}}["), Ok(1));
    }

    #[test]
    fn the_limit_itself_passes_and_one_more_does_not() {
        let nested = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert_eq!(json_depth(&nested(MAX_JSON_DEPTH)), Ok(MAX_JSON_DEPTH));
        assert_eq!(
            json_depth(&nested(MAX_JSON_DEPTH + 1)),
            Err(NestingDepthError)
        );
    }

    #[test]
    fn the_error_names_the_limit() {
        assert_eq!(
            check_node_depth(MAX_NODE_DEPTH + 1)
                .expect_err("over the limit")
                .to_string(),
            "document nests deeper than 128 levels"
        );
        assert_eq!(check_node_depth(MAX_NODE_DEPTH), Ok(()));
    }

    /// Cost of the scan on a large document. Run with
    /// `cargo test -p de-util --release scan_speed -- --ignored --nocapture`.
    #[test]
    #[ignore = "timing probe; run in release"]
    fn scan_speed() {
        let node = r##"{"type":"rectangle","id":"n12345","name":"Card","x":12.5,"y":40,"width":320,"height":200,"fill":[{"type":"solid","color":"#ffffff"}],"children":[]},"##;
        let nodes = node.repeat(50 * 1024 * 1024 / node.len());
        let image = format!("[\"{}\"]", "iVBORw0KGgoAAAANSUhEUg".repeat(2_300_000));
        for (name, src) in [("nodes", nodes), ("one image", image)] {
            let started = std::time::Instant::now();
            let depth = json_depth(&src);
            println!(
                "{name}: {} MiB in {:?} ({depth:?})",
                src.len() >> 20,
                started.elapsed()
            );
        }
    }
}
