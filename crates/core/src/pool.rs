//! Runs independent jobs on several threads and hands over their results in order.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, mpsc};

/// Calls `job(i)` for `i` in `0..n` on up to `threads` threads and `sink(i, result)` on the calling
/// thread in increasing order. At most `threads * 2` results wait at any time, which bounds memory.
/// Stops at the first error of a job or of the sink.
pub fn ordered<T: Send, E: Send>(
    threads: usize,
    n: usize,
    job: impl Fn(usize) -> Result<T, E> + Sync,
    mut sink: impl FnMut(usize, T) -> Result<(), E>,
) -> Result<(), E> {
    let threads = threads.clamp(1, n.max(1));
    if threads == 1 {
        return (0..n).try_for_each(|i| sink(i, job(i)?));
    }
    let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let (written, moved) = (Mutex::new(0usize), Condvar::new());
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|s| {
        // Whatever ends this scope, even a panic, must wake waiting workers, or it would never end.
        struct Halt<'a>(&'a AtomicBool, &'a Mutex<usize>, &'a Condvar);
        impl Drop for Halt<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
                drop(self.1.lock());
                self.2.notify_all();
            }
        }
        let _halt = Halt(&stop, &written, &moved);
        for _ in 0..threads {
            let (tx, job, next, stop, written, moved) = (tx.clone(), &job, &next, &stop, &written, &moved);
            s.spawn(move || {
                // Without this a panic would leave the others waiting for a result that never comes.
                struct Panic<'a>(Option<Halt<'a>>);
                impl Drop for Panic<'_> {
                    fn drop(&mut self) {
                        if !std::thread::panicking() {
                            std::mem::forget(self.0.take());
                        }
                    }
                }
                let _panic = Panic(Some(Halt(stop, written, moved)));
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if i >= n {
                        return;
                    }
                    if let Ok(w) = written.lock() {
                        let waiting = |w: &mut usize| i >= *w + threads * 2 && !stop.load(Ordering::SeqCst);
                        drop(moved.wait_while(w, waiting));
                    }
                    if stop.load(Ordering::SeqCst) || tx.send((i, job(i))).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        let mut early = BTreeMap::new();
        let mut want = 0;
        for (i, r) in rx {
            early.insert(i, r?);
            while let Some(v) = early.remove(&want) {
                sink(want, v)?;
                want += 1;
                if let Ok(mut w) = written.lock() {
                    *w = want;
                }
                moved.notify_all();
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_arrive_in_order_and_errors_stop_the_work() {
        for threads in [1, 3, 16] {
            let mut got = Vec::new();
            let job = |i: usize| {
                std::thread::sleep(std::time::Duration::from_micros((i * 37 % 11) as u64 * 50));
                Ok::<_, usize>(i * i)
            };
            ordered(threads, 200, job, |i, v| {
                got.push((i, v));
                Ok(())
            })
            .unwrap();
            assert!(got.iter().enumerate().all(|(k, &(i, v))| k == i && v == i * i) && got.len() == 200);
            assert_eq!(ordered(threads, 1000, |i| if i == 57 { Err(i) } else { Ok(i) }, |_, _| Ok(())), Err(57));
            assert_eq!(ordered(threads, 1000, Ok, |i, _| if i == 90 { Err(i) } else { Ok(()) }), Err(90));
        }
    }

    #[test]
    fn a_panic_in_a_job_ends_the_run() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let job = |i: usize| if i == 3 { panic!("expected") } else { Ok::<_, ()>(i) };
            let r = std::panic::catch_unwind(|| ordered(4, 1000, job, |_, _| Ok(())));
            tx.send(r.is_err())
        });
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(20)), Ok(true));
    }
}
