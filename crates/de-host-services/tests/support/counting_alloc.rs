//! A global allocator that counts live heap bytes and their peak, so a
//! benchmark can say exactly how much memory a call held (#456).
//!
//! Wraps the system allocator; two relaxed atomics per allocation.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A counter alone on its cache line (128 bytes on Apple silicon). Copy
/// threads update both on every allocation; on a shared line that slows them
/// down, and where the linker puts the two differs from build to build.
#[repr(align(128))]
struct Counter(AtomicUsize);

static LIVE: Counter = Counter(AtomicUsize::new(0));
static PEAK: Counter = Counter(AtomicUsize::new(0));

/// Install with `#[global_allocator] static ALLOC: Counting = Counting;`.
pub struct Counting;

// SAFETY: every call forwards to `System` unchanged; the counters only
// observe the sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = System.alloc(layout);
        if !ptr.is_null() {
            grew(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = System.alloc_zeroed(layout);
        if !ptr.is_null() {
            grew(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        LIVE.0.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new = System.realloc(ptr, layout, new_size);
        if !new.is_null() {
            if new_size >= layout.size() {
                grew(new_size - layout.size());
            } else {
                LIVE.0
                    .fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        new
    }
}

fn grew(by: usize) {
    let now = LIVE.0.fetch_add(by, Ordering::Relaxed) + by;
    PEAK.0.fetch_max(now, Ordering::Relaxed);
}

/// Heap bytes allocated and not yet freed.
pub fn live() -> usize {
    LIVE.0.load(Ordering::Relaxed)
}

/// The highest [`live`] since the last [`reset_peak`].
pub fn peak() -> usize {
    PEAK.0.load(Ordering::Relaxed)
}

/// Start a new peak window at the current level; returns that level.
pub fn reset_peak() -> usize {
    let now = live();
    PEAK.0.store(now, Ordering::Relaxed);
    now
}
