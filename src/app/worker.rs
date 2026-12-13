//! Evaluates the input off the UI thread, so a slow result never freezes the window (R-10).
//!
//! Each request runs on a thread of its own. A newer request never waits for an older one: the
//! older thread is told to stop (the engine checks the flag between steps) and left to finish
//! in the background, and whatever it computes is dropped. At most `MAX_ABANDONED` such threads
//! may still be running; past that, a new request waits for one of them to end, so a burst of
//! huge inputs can't pile up CPU and memory.

use crate::engine::{self, Settings, Value};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Superseded evaluations still running (one big bignum operation can't be interrupted).
const MAX_ABANDONED: usize = 2;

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

/// A thread's reply: its generation, and its outcome unless it was superseded.
type Reply = (u64, Option<Outcome>);

pub struct Worker {
    outbox: Sender<Reply>,
    replies: Receiver<Reply>,
    notify: Arc<dyn Fn() + Send + Sync>,
    /// Generation of the newest request. Replies for any other are stale and dropped.
    generation: u64,
    /// Threads that haven't replied yet, by generation, with their stop flag.
    running: Vec<(u64, Arc<AtomicBool>)>,
    /// The newest request, waiting for a thread slot.
    queued: Option<Request>,
}

impl Worker {
    /// `notify` runs on a worker thread after each reply, to wake the UI.
    pub fn spawn(notify: impl Fn() + Send + Sync + 'static) -> Self {
        let (outbox, replies) = mpsc::channel();
        Self {
            outbox,
            replies,
            notify: Arc::new(notify),
            generation: 0,
            running: Vec::new(),
            queued: None,
        }
    }

    /// Evaluate a request, superseding any earlier one.
    pub fn request(&mut self, req: Request) {
        self.cancel();
        self.queued = Some(req);
        self.start_queued();
    }

    /// Supersede any outstanding request without starting a new one.
    pub fn cancel(&mut self) {
        self.generation += 1;
        self.queued = None;
        for (_, stop) in &self.running {
            stop.store(true, Ordering::Relaxed);
        }
        // Every reply already in is stale now: take them so their threads stop counting.
        while let Ok((generation, _)) = self.replies.try_recv() {
            self.finished(generation);
        }
    }

    /// The newest request's outcome, if it arrives within `wait` (zero: only if it's there).
    /// Also drops stale replies, so call it every frame to free their memory promptly.
    pub fn result(&mut self, wait: Duration) -> Option<Outcome> {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.replies.recv_timeout(left) {
                Ok((generation, outcome)) => {
                    self.finished(generation);
                    if generation == self.generation {
                        return outcome;
                    }
                }
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    fn finished(&mut self, generation: u64) {
        self.running.retain(|(g, _)| *g != generation);
        self.start_queued();
    }

    fn start_queued(&mut self) {
        // Everything running is superseded once a request is queued.
        if self.running.len() > MAX_ABANDONED {
            return;
        }
        let Some(req) = self.queued.take() else {
            return;
        };
        let generation = self.generation;
        let stop = Arc::new(AtomicBool::new(false));
        self.running.push((generation, stop.clone()));
        let (outbox, notify) = (self.outbox.clone(), self.notify.clone());
        std::thread::Builder::new()
            .name("eval".into())
            .spawn(move || {
                let outcome = evaluate(&req, &stop);
                // A superseded result can be a huge number: drop it here, not in the UI.
                let outcome = (!stop.load(Ordering::Relaxed)).then_some(outcome);
                if outbox.send((generation, outcome)).is_ok() {
                    notify();
                }
            })
            .expect("failed to start an evaluation thread");
    }
}

fn evaluate(req: &Request, stop: &AtomicBool) -> Outcome {
    // An engine bug must still reply: the UI would wait for this result forever.
    catch_unwind(AssertUnwindSafe(|| {
        let env = engine::Env {
            ans: req.ans.as_ref(),
            vars: &req.vars,
            steps: &req.steps,
            cancel: Some(stop),
        };
        let out = engine::eval_in(&req.input, &env, &req.settings)?;
        // Formatting a huge number takes as long as computing it: skip it once superseded.
        let text = if stop.load(Ordering::Relaxed) {
            String::new()
        } else {
            engine::decimal(&out.value, req.settings.digits)
        };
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
            too_large: None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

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

    /// Takes many seconds unless stopped: 500000! under the raised limit.
    fn slow() -> Request {
        let mut r = req("500000!", None);
        r.settings.max_bits = engine::MAX_BITS_CONFIRMED;
        r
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
    fn a_slow_request_does_not_block_the_next() {
        let mut w = Worker::spawn(|| {});
        w.request(slow());
        assert!(
            w.result(Duration::from_millis(50)).is_none(),
            "still computing"
        );
        let start = Instant::now();
        w.request(req("6*7", None));
        assert_eq!(text(w.result(LONG)), "42");
        assert!(start.elapsed() < Duration::from_secs(1));
        // The abandoned thread sees its stop flag and ends soon after.
        let deadline = Instant::now() + LONG;
        while !w.running.is_empty() && Instant::now() < deadline {
            w.result(Duration::from_millis(10));
        }
        assert!(w.running.is_empty());
    }

    #[test]
    fn abandoned_threads_are_bounded() {
        let mut w = Worker::spawn(|| {});
        for _ in 0..10 {
            w.request(slow());
            assert!(w.running.len() <= MAX_ABANDONED + 1);
        }
        // The newest request still gets its turn once the stopped ones have ended.
        w.request(req("2**10", None));
        assert!(w.running.len() <= MAX_ABANDONED + 1);
        assert_eq!(text(w.result(LONG)), "1024");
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
        w.request(req("2 ** 10000000", None));
        let e = w.result(LONG).unwrap().err().unwrap();
        assert_eq!(e.too_large, Some(3010300));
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
