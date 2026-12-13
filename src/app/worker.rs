//! One long-lived thread that evaluates the input off the UI thread, so a slow result never
//! freezes the window (R-10). It always works on the newest request and skips older ones.

use crate::engine::{self, Settings, Value};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// A finished evaluation: the value, its decimal text, the variable it assigns (R-11), and the
/// unit label from a trailing `in MiB` (R-13).
pub struct Done {
    pub value: Value,
    pub text: String,
    pub assign: Option<String>,
    pub unit: Option<&'static str>,
}

/// The result, or why the input can't be evaluated.
pub type Outcome = Result<Done, engine::Error>;

/// Everything an evaluation needs, owned so it can move to the worker thread.
pub struct Request {
    pub input: String,
    pub ans: Option<Value>,
    pub vars: HashMap<String, Value>,
    /// Results of the `#id` steps the input refers to.
    pub steps: HashMap<i64, Value>,
    pub settings: Settings,
}

pub struct Worker {
    requests: Sender<(u64, Request)>,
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
                while let Some((generation, req)) = latest(&inbox) {
                    if outbox.send((generation, evaluate(&req))).is_err() {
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
    pub fn request(&mut self, req: Request) {
        self.generation += 1;
        // The thread only stops once `self` is dropped, so this can't fail.
        let _ = self.requests.send((self.generation, req));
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
fn latest(inbox: &Receiver<(u64, Request)>) -> Option<(u64, Request)> {
    let mut req = inbox.recv().ok()?;
    while let Ok(newer) = inbox.try_recv() {
        req = newer;
    }
    Some(req)
}

fn evaluate(req: &Request) -> Outcome {
    // An engine bug must not kill the thread: every later result would hang forever.
    catch_unwind(AssertUnwindSafe(|| {
        let env = engine::Env {
            ans: req.ans.as_ref(),
            vars: &req.vars,
            steps: &req.steps,
        };
        let out = engine::eval_in(&req.input, &env, &req.settings)?;
        let text = engine::decimal(&out.value, req.settings.digits);
        Ok(Done {
            value: out.value,
            text,
            assign: out.assign,
            unit: out.unit,
        })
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
        outcome.expect("no result").expect("eval error").text
    }

    fn req(input: &str, ans: Option<Value>) -> Request {
        Request {
            input: input.into(),
            ans,
            vars: HashMap::new(),
            steps: HashMap::new(),
            settings: Settings::default(),
        }
    }

    #[test]
    fn latest_request_wins() {
        let (tx, rx) = mpsc::channel();
        for generation in 1..=3 {
            tx.send((generation, req(&generation.to_string(), None)))
                .unwrap();
        }
        let (generation, r) = latest(&rx).unwrap();
        assert_eq!((generation, r.input.as_str()), (3, "3"));
        assert!(rx.try_recv().is_err());
        drop(tx);
        assert!(latest(&rx).is_none());
    }

    #[test]
    fn superseded_results_are_dropped() {
        let mut w = Worker::spawn(|| {});
        w.request(req("1+1", None));
        w.request(req("2+3", None));
        assert_eq!(text(w.result(LONG)), "5");
        assert!(w.result(Duration::ZERO).is_none());
    }

    #[test]
    fn cancel_drops_the_pending_result() {
        let mut w = Worker::spawn(|| {});
        w.request(req("1+1", None));
        w.cancel();
        assert!(w.result(Duration::from_millis(200)).is_none());
    }

    #[test]
    fn errors_and_ans_come_through() {
        let mut w = Worker::spawn(|| {});
        w.request(req("1+", None));
        assert!(w.result(LONG).unwrap().is_err());
        w.request(req("ans*2", Some(Value::from(21))));
        assert_eq!(text(w.result(LONG)), "42");
        let mut r = req("x = y + #3", None);
        r.vars.insert("y".into(), Value::from(1));
        r.steps.insert(3, Value::from(2));
        w.request(r);
        let done = w.result(LONG).unwrap().unwrap();
        assert_eq!(
            (done.text.as_str(), done.assign.as_deref()),
            ("3", Some("x"))
        );
        w.request(req("3 GiB in MiB", None));
        let done = w.result(LONG).unwrap().unwrap();
        assert_eq!((done.text.as_str(), done.unit), ("3072", Some("MiB")));
    }

    #[test]
    fn notifies_after_each_reply() {
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        let mut w = Worker::spawn(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        w.request(req("7", None));
        assert_eq!(text(w.result(LONG)), "7");
        // The notification follows the send: give it a moment.
        let deadline = Instant::now() + LONG;
        while count.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}
