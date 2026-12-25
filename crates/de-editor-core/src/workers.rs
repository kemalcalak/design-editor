//! Work on a document's top-level nodes spread over the machine's cores.

/// Copying and comparing nodes is memory-bound: more threads mostly contend
/// for the allocator.
pub const MAX_WORKERS: usize = 8;
/// Node work recurses as deep as the node tree, so workers get the stack the
/// threads they stand in for have.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) const WORKER_STACK: usize = crate::nesting_depth::DOCUMENT_STACK_BYTES;

/// `items` mapped through `work` in order, on several cores when the caller
/// finds that `worthwhile` (starting the threads costs a few hundred
/// microseconds). Boards differ wildly in size, so workers pull one item at a
/// time. A browser build has one thread and does it there.
pub fn on_workers<T: Send, R: Send>(
    worthwhile: bool,
    items: Vec<T>,
    work: impl Fn(T) -> R + Sync,
) -> Vec<R> {
    #[cfg(not(target_arch = "wasm32"))]
    if worthwhile && items.len() > 1 {
        return spread(items, work);
    }
    let _ = worthwhile;
    items.into_iter().map(work).collect()
}

/// `main` on this thread and, when `worthwhile`, `aside` on another one
/// meanwhile; else `aside` runs after it.
pub fn beside<A: Send, M>(
    worthwhile: bool,
    aside: impl FnOnce() -> A + Send,
    main: impl FnOnce() -> M,
) -> (A, M) {
    #[cfg(not(target_arch = "wasm32"))]
    if worthwhile {
        // Whoever takes it runs it: a refused thread never does.
        let waiting = std::sync::Mutex::new(Some(aside));
        let take = || {
            waiting
                .lock()
                .expect("nothing panics under the lock")
                .take()
        };
        return std::thread::scope(|scope| {
            let helper = std::thread::Builder::new()
                .stack_size(WORKER_STACK)
                .spawn_scoped(scope, || take().map(|aside| aside()))
                .ok();
            let main = main();
            let done = helper.and_then(|helper| match helper.join() {
                Ok(done) => done,
                Err(panic) => std::panic::resume_unwind(panic),
            });
            let aside = done.or_else(|| take().map(|aside| aside()));
            (aside.expect("one of the threads ran it"), main)
        });
    }
    let _ = worthwhile;
    let main = main();
    (aside(), main)
}

#[cfg(not(target_arch = "wasm32"))]
fn spread<T: Send, R: Send>(items: Vec<T>, work: impl Fn(T) -> R + Sync) -> Vec<R> {
    use std::sync::Mutex;

    let count = items.len();
    let queue = Mutex::new(items.into_iter().enumerate());
    let run = || {
        let mut done: Vec<(usize, R)> = Vec::new();
        loop {
            let next = queue.lock().expect("no item panics under the lock").next();
            let Some((at, item)) = next else {
                return done;
            };
            done.push((at, work(item)));
        }
    };
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_WORKERS)
        .min(count);
    let mut slots: Vec<Option<R>> = (0..count).map(|_| None).collect();
    std::thread::scope(|scope| {
        let helpers: Vec<_> = (1..workers)
            // A refused thread leaves its share to the others.
            .filter_map(|_| {
                std::thread::Builder::new()
                    .stack_size(WORKER_STACK)
                    .spawn_scoped(scope, run)
                    .ok()
            })
            .collect();
        let mut place = |done: Vec<(usize, R)>| {
            for (at, result) in done {
                slots[at] = Some(result);
            }
        };
        place(run());
        for helper in helpers {
            match helper.join() {
                Ok(done) => place(done),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
    });
    slots
        .into_iter()
        .map(|slot| slot.expect("every item was worked"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_keep_the_order_of_the_items() {
        for (worthwhile, count) in [(true, 500), (true, 1), (true, 0), (false, 40)] {
            let items: Vec<usize> = (0..count).collect();
            let want: Vec<usize> = items.iter().map(|i| i * 3).collect();
            assert_eq!(on_workers(worthwhile, items, |i| i * 3), want);
        }
    }

    #[test]
    fn work_beside_the_main_thread_comes_back_with_it() {
        for worthwhile in [true, false] {
            let text = String::from("aside");
            assert_eq!(beside(worthwhile, || text.len(), || "main"), (5, "main"));
        }
    }

    #[test]
    #[should_panic(expected = "item 70")]
    fn a_panic_reaches_the_caller() {
        on_workers(true, (0..100).collect(), |i: usize| {
            assert!(i != 70, "item 70");
        });
    }
}
