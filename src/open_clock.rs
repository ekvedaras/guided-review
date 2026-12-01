//! The phases of one open of a review, each a line in the app's log, so a report of a slow open names
//! the phase that took the time instead of a guess.

use std::fmt::Display;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

/// Times one open from the request to the first painted frame. Each phase writes one line:
/// `open <subject>: <phase> at <total> ms (+<since the phase before> ms)`. A silent clock writes
/// nothing, for the builds that are not an open the reviewer waits for.
#[derive(Clone, Default)]
pub struct OpenClock(Option<Arc<Started>>);

struct Started {
    subject: String,
    at: Instant,
    last_phase: Mutex<Instant>,
}

impl OpenClock {
    pub fn start(subject: &impl Display) -> Self {
        let now = Instant::now();
        Self(Some(Arc::new(Started {
            subject: subject.to_string(),
            at: now,
            last_phase: Mutex::new(now),
        })))
    }

    pub fn silent() -> Self {
        Self(None)
    }

    pub fn phase(&self, phase: &str) {
        let Some(started) = &self.0 else {
            return;
        };
        let now = Instant::now();
        let mut last = started
            .last_phase
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let since_last = now.duration_since(*last);
        *last = now;
        eprintln!(
            "open {}: {phase} at {:.0} ms (+{:.0} ms)",
            started.subject,
            now.duration_since(started.at).as_secs_f64() * 1000.,
            since_last.as_secs_f64() * 1000.,
        );
    }
}
