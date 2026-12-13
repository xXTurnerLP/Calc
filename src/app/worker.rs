//! One long-lived thread that evaluates the input off the UI thread, so a slow result never
//! freezes the window (R-10). It always works on the newest request and skips older ones.

use crate::engine::{self, Settings, Value};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// The value and its decimal text, or why the input can't be evaluated.
pub type Outcome = Result<(Value, String), engine::Error>;

struct Request {
    generation: u64,
    input: String,
    ans: Option<Value>,
    settings: Settings,
}

pub struct Worker {
    requests: Sender<Request>,
    replies: Receiver<(u64, Outcome)>,
    /// Generation of the newest request. Replies for any other are stale and dropped.
    generation: u64,
}

impl Worker {
    /// `notify` runs on the worker thread after each reply, to wake the UI.
    pub fn spawn(notify: impl Fn() + Send + 'static) -> Self {
        let (requests, inbox) = mpsc::channel();
        let (outbox, replies) = mpsc::channel();
        std::thread::Builder::new()
            .name("eval".into())
            .spawn(move || {
                while let Some(req) = latest(&inbox) {
                    if outbox.send((req.generation, evaluate(&req))).is_err() {
                        break;
                    }
                    notify();
                }
            })
            .expect("failed to start the evaluation thread");
        Self {
            requests,
            replies,
            generation: 0,
        }
    }

    /// Evaluate `input`, superseding any earlier request.
    pub fn request(&mut self, input: &str, ans: Option<&Value>, settings: &Settings) {
        self.generation += 1;
        // The thread only stops once `self` is dropped, so this can't fail.
        let _ = self.requests.send(Request {
            generation: self.generation,
            input: input.to_string(),
            ans: ans.cloned(),
            settings: settings.clone(),
        });
    }

    /// Supersede any outstanding request without starting a new one.
    pub fn cancel(&mut self) {
        self.generation += 1;
    }

    /// The newest request's outcome, if it arrives within `wait` (zero: only if it's there).
    pub fn result(&self, wait: Duration) -> Option<Outcome> {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.replies.recv_timeout(left) {
                Ok((generation, outcome)) if generation == self.generation => return Some(outcome),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

/// Block for a request, then skip ahead to the newest one queued. None once the UI is gone.
fn latest(inbox: &Receiver<Request>) -> Option<Request> {
    let mut req = inbox.recv().ok()?;
    while let Ok(newer) = inbox.try_recv() {
        req = newer;
    }
    Some(req)
}

fn evaluate(req: &Request) -> Outcome {
    // An engine bug must not kill the thread: every later result would hang forever.
    catch_unwind(AssertUnwindSafe(|| {
        let v = engine::eval(&req.input, req.ans.as_ref(), &req.settings)?;
        let text = engine::decimal(&v, req.settings.digits);
        Ok((v, text))
    }))
    .unwrap_or_else(|_| {
        Err(engine::Error {
            msg: "Internal error while evaluating".into(),
            span: 0..req.input.len(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const LONG: Duration = Duration::from_secs(30);

    fn text(outcome: Option<Outcome>) -> String {
        outcome.expect("no result").expect("eval error").1
    }

    #[test]
    fn latest_request_wins() {
        let (tx, rx) = mpsc::channel();
        for generation in 1..=3 {
            let input = generation.to_string();
            let settings = Settings::default();
            tx.send(Request {
                generation,
                input,
                ans: None,
                settings,
            })
            .unwrap();
        }
        let req = latest(&rx).unwrap();
        assert_eq!((req.generation, req.input.as_str()), (3, "3"));
        assert!(rx.try_recv().is_err());
        drop(tx);
        assert!(latest(&rx).is_none());
    }

    #[test]
    fn superseded_results_are_dropped() {
        let mut w = Worker::spawn(|| {});
        let s = Settings::default();
        w.request("1+1", None, &s);
        w.request("2+3", None, &s);
        assert_eq!(text(w.result(LONG)), "5");
        assert!(w.result(Duration::ZERO).is_none());
    }

    #[test]
    fn cancel_drops_the_pending_result() {
        let mut w = Worker::spawn(|| {});
        w.request("1+1", None, &Settings::default());
        w.cancel();
        assert!(w.result(Duration::from_millis(200)).is_none());
    }

    #[test]
    fn errors_and_ans_come_through() {
        let mut w = Worker::spawn(|| {});
        let s = Settings::default();
        w.request("1+", None, &s);
        assert!(w.result(LONG).unwrap().is_err());
        let ans = engine::eval("21", None, &s).unwrap();
        w.request("ans*2", Some(&ans), &s);
        assert_eq!(text(w.result(LONG)), "42");
    }

    #[test]
    fn notifies_after_each_reply() {
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        let mut w = Worker::spawn(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        w.request("7", None, &Settings::default());
        assert_eq!(text(w.result(LONG)), "7");
        // The notification follows the send: give it a moment.
        let deadline = Instant::now() + LONG;
        while count.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}
