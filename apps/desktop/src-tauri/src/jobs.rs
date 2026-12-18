//! Long work (exports, transcription) on a small pool: at most `workers` jobs run at once, the
//! rest wait in order. Each job has a cancel token and reports through events:
//! `job://progress {id, fraction, stage}` (at most 10 a second per job), then either
//! `job://done {id, outputs}` or `job://failed {id, error}`.
use crate::state::{ApiError, EventSink, lock};
use rs_core::CancelToken;
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Reports progress: fraction 0..1 and a short stage name.
pub type Progress<'a> = &'a mut dyn FnMut(f64, &str);
pub type Work = Box<dyn FnOnce(&CancelToken, Progress) -> rs_core::Result<Vec<PathBuf>> + Send>;

struct Job {
    id: String,
    token: CancelToken,
    work: Work,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Job>,
    /// Every job not finished yet (waiting or running).
    tokens: HashMap<String, CancelToken>,
    shutdown: bool,
}

struct Shared {
    q: Mutex<Queue>,
    cv: Condvar,
    events: Arc<dyn EventSink>,
    /// Failed jobs are written here.
    log: Option<Arc<crate::applog::Log>>,
}

pub struct Jobs {
    sh: Arc<Shared>,
}

impl Jobs {
    pub fn new(events: Arc<dyn EventSink>, workers: usize, log: Option<Arc<crate::applog::Log>>) -> Jobs {
        let sh = Arc::new(Shared {
            q: Mutex::new(Queue::default()),
            cv: Condvar::new(),
            events,
            log,
        });
        for n in 0..workers {
            let s = sh.clone();
            // a worker that fails to start leaves fewer workers; jobs still run on the others
            let _ = std::thread::Builder::new()
                .name(format!("rs-job-{n}"))
                .spawn(move || worker(&s));
        }
        Jobs { sh }
    }

    /// Queue `work`; returns the job id.
    pub fn submit(&self, work: Work) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let token = CancelToken::new();
        let mut q = lock(&self.sh.q);
        q.tokens.insert(id.clone(), token.clone());
        q.waiting.push_back(Job {
            id: id.clone(),
            token,
            work,
        });
        drop(q);
        self.sh.cv.notify_one();
        id
    }

    /// Cancel a waiting or running job. Unknown or finished jobs are invalid.
    pub fn cancel(&self, id: &str) -> Result<(), ApiError> {
        match lock(&self.sh.q).tokens.get(id) {
            Some(t) => {
                t.cancel();
                Ok(())
            }
            None => Err(ApiError::invalid(format!("no running job '{id}'"))),
        }
    }

    /// Cancel everything and let the workers end.
    pub fn shutdown(&self) {
        let mut q = lock(&self.sh.q);
        q.shutdown = true;
        for t in q.tokens.values() {
            t.cancel();
        }
        drop(q);
        self.sh.cv.notify_all();
    }
}

fn worker(sh: &Shared) {
    loop {
        let job = {
            let mut q = lock(&sh.q);
            loop {
                if let Some(j) = q.waiting.pop_front() {
                    break j;
                }
                if q.shutdown {
                    return;
                }
                q = sh.cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        let Job { id, token, work } = job;
        let ev = &sh.events;
        let r = if token.is_cancelled() {
            Err(rs_core::Error::Cancelled)
        } else {
            ev.emit(
                "job://progress",
                json!({"id": id, "fraction": 0.0, "stage": "starting"}),
            );
            let mut last = Instant::now();
            let mut progress = |f: f64, stage: &str| {
                if last.elapsed() >= Duration::from_millis(100) || f >= 1.0 {
                    last = Instant::now();
                    ev.emit(
                        "job://progress",
                        json!({"id": id, "fraction": f.clamp(0.0, 1.0), "stage": stage}),
                    );
                }
            };
            // a panicking job must not take the worker (and every later job) with it
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&token, &mut progress)))
                .unwrap_or_else(|_| Err(rs_core::Error::Media("the job failed unexpectedly".into())))
        };
        lock(&sh.q).tokens.remove(&id);
        match r {
            Ok(outputs) => ev.emit("job://done", json!({"id": id, "outputs": outputs})),
            Err(e) => {
                let e = ApiError::from(e);
                if let Some(log) = &sh.log {
                    log.write("error", &format!("job {id} failed: [{}] {}", e.code, e.message));
                }
                ev.emit("job://failed", json!({"id": id, "error": e}));
            }
        }
    }
}
