use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

const ITEMS_PER_THREAD: usize = 16;
/// File systems lock folders while they change, so more threads only wait for each other.
const MAX_THREADS: usize = 8;

/// `items.iter().map(f)` on several threads, with the results in the same order.
///
/// Short lists run on the calling thread, where starting threads would cost more than it saves.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    map_on_threads(items, ITEMS_PER_THREAD, f)
}

/// [`par_map`] for items that are each worth a thread, such as whole folders or programs to run.
pub fn par_map_large<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    map_on_threads(items, 1, f)
}

fn map_on_threads<T: Sync, R: Send>(
    items: &[T],
    items_per_thread: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    let threads = items
        .len()
        .div_ceil(items_per_thread)
        .min(cores)
        .min(MAX_THREADS);
    if threads <= 1 {
        return items.iter().map(f).collect();
    }

    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::with_capacity(items.len() / threads + 1);
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else {
                return done;
            };
            done.push((index, f(item)));
        }
    };
    let mut results = thread::scope(|scope| {
        let others: Vec<_> = (1..threads).map(|_| scope.spawn(work)).collect();
        let mut results = work();
        for other in others {
            match other.join() {
                Ok(part) => results.extend(part),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        results
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_order_across_threads() {
        let items: Vec<usize> = (0..5_000).collect();
        let expected: Vec<usize> = items.iter().map(|n| n * 2).collect();
        assert_eq!(par_map(&items, |n| n * 2), expected);
    }
}
