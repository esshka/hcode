//! The same work for many things at the same time.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::{available_parallelism, scope};

const MAX_THREADS: usize = 8;

/// The results in the sequence of `all`. A thread for fewer things than `few` costs more than it gives.
pub fn map<T: Sync, R: Send>(all: &[T], few: usize, work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let most = available_parallelism().map_or(1, |n| n.get().min(MAX_THREADS));
    let threads = most.min(all.len().div_ceil(few));
    if threads < 2 {
        return all.iter().map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let one = || {
        let turns = std::iter::from_fn(|| {
            let i = next.fetch_add(1, Ordering::Relaxed);
            all.get(i).map(|x| (i, work(x)))
        });
        turns.collect::<Vec<_>>()
    };
    let mut out: Vec<(usize, R)> = scope(|s| {
        let threads: Vec<_> = (0..threads).map(|_| s.spawn(one)).collect();
        let done = threads.into_iter().map(|t| t.join().expect("no panic"));
        done.flatten().collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_have_the_sequence_of_the_input() {
        for n in [0, 1, 7, 1000] {
            let all: Vec<usize> = (0..n).collect();
            let want: Vec<usize> = all.iter().map(|x| x * 2).collect();
            assert_eq!(map(&all, 4, |x| x * 2), want);
        }
    }
}
