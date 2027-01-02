// Single-process tokio runtime that BrowserState dispatches blocking I/O
// onto via `spawn_blocking`. Phase 5.8a only ships the refresh path through
// here; navigate / navigate_to_href stay synchronous until 5.8b proves out
// the test-driving pattern. The runtime is lazily created on first access
// so unit tests that never touch the network never spin up worker threads.
//
// Multi-threaded flavour is intentional: blocking I/O lives on the
// `spawn_blocking` thread pool, separate from the (currently unused)
// async worker pool. We pay the runtime overhead once per process.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use tokio::runtime::Runtime;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

pub fn handle() -> &'static Runtime {
    RUNTIME.get_or_init(|| Runtime::new().expect("failed to start tokio runtime"))
}

type Job = Box<dyn FnOnce() + Send>;

/// Downloads of one kind for one document: [`Self::MOST`] of them at once,
/// each on a worker, and the rest in line. What is still in line when the
/// document goes is never started.
#[derive(Default)]
pub(crate) struct Line(Arc<Mutex<Waiting>>);

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<Job>,
    workers: usize,
}

impl Waiting {
    /// The next for a worker, which is done when there is none.
    fn next(&mut self) -> Option<Job> {
        let next = self.jobs.pop_front();
        self.workers -= usize::from(next.is_none());
        next
    }
}

fn hold(waiting: &Mutex<Waiting>) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Line {
    const MOST: usize = crate::resource::MAX_AT_ONCE;

    pub(crate) fn run(&self, job: impl FnOnce() + Send + 'static) {
        let mut waiting = hold(&self.0);
        waiting.jobs.push_back(Box::new(job));
        if waiting.workers == Self::MOST {
            return;
        }
        waiting.workers += 1;
        drop(waiting);
        let waiting = self.0.clone();
        handle().spawn_blocking(move || {
            loop {
                let Some(job) = hold(&waiting).next() else {
                    return;
                };
                // (One that panics is an answer that never comes, not a
                // worker less.)
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            }
        });
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        hold(&self.0).jobs.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_line_starts_so_many_at_once_and_none_when_it_is_gone() {
        let line = Line::default();
        let (started, starts) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let gate = Arc::new(Mutex::new(gate));
        let count = Line::MOST + 10;
        for index in 0..count {
            let (started, gate) = (started.clone(), gate.clone());
            line.run(move || {
                let _ = started.send(index);
                let _ = gate.lock().map(|gate| gate.recv());
                assert!(index != 3, "one that panics");
            });
        }
        let soon = std::time::Duration::from_millis(200);
        let first: Vec<usize> = std::iter::from_fn(|| starts.recv_timeout(soon).ok()).collect();
        assert_eq!(first.len(), Line::MOST);
        // One over, one more; and a line that is gone starts no other.
        release.send(()).unwrap();
        assert_eq!(starts.recv().unwrap(), Line::MOST);
        drop(line);
        for _ in 0..count {
            let _ = release.send(());
        }
        drop(release);
        assert!(starts.recv_timeout(soon).is_err());
    }
}
