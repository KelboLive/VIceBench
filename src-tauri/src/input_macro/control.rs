//! What everything that moves the player or the camera has in common: how it's
//! told to stop, and how it can end.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// How soon a stop is noticed while waiting.
const SLICE: Duration = Duration::from_millis(20);

#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Completed,
    Stopped,
    /// A newer one took over, and what this one was moving is its now.
    Superseded,
    Failed(String),
}

/// One driver's side of the shared stop flag and generation counter.
#[derive(Clone)]
pub struct Control {
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) current: Arc<AtomicU64>,
    pub(crate) mine: u64,
}

impl Control {
    /// Why this driver should end now, if it should.
    pub(crate) fn ended(&self) -> Option<End> {
        if self.current.load(Ordering::Relaxed) != self.mine {
            Some(End::Superseded)
        } else if self.stop.load(Ordering::Relaxed) {
            Some(End::Stopped)
        } else {
            None
        }
    }

    /// Waits until `deadline`, or says why it stopped waiting.
    pub(crate) fn wait_until(&self, deadline: Instant) -> Option<End> {
        loop {
            if let Some(end) = self.ended() {
                return Some(end);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            thread::sleep(left.min(SLICE));
        }
    }

    pub(crate) fn wait(&self, time: Duration) -> Option<End> {
        match Instant::now().checked_add(time) {
            Some(deadline) => self.wait_until(deadline),
            None => self.ended(),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test() -> Self {
        Self {
            stop: Arc::default(),
            current: Arc::default(),
            mine: 0,
        }
    }
}
