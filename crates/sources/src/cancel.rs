use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type Wake = Box<dyn Fn() + Send>;

/// Stops work in progress. Clones share one state, so cancelling any of them stops what
/// was given another: a running git program is killed at once.
#[derive(Clone, Default)]
pub struct Cancel(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    cancelled: bool,
    next: u64,
    watchers: Vec<(u64, Wake)>,
}

/// Wakes a waiting thread on cancellation until dropped.
pub(crate) struct Watch<'a> {
    cancel: &'a Cancel,
    id: u64,
}

impl Cancel {
    /// A handle that is not cancelled.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancels the work, now and for good.
    pub fn cancel(&self) {
        let mut state = self.state();
        state.cancelled = true;
        for (_, wake) in state.watchers.drain(..) {
            wake();
        }
    }

    /// Whether [`Cancel::cancel`] was called.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.state().cancelled
    }

    /// Calls `wake` once when cancelled, at once if it already is.
    pub(crate) fn watch(&self, wake: impl Fn() + Send + 'static) -> Watch<'_> {
        let mut state = self.state();
        let id = state.next;
        state.next += 1;
        if state.cancelled {
            wake();
        } else {
            state.watchers.push((id, Box::new(wake)));
        }
        Watch { cancel: self, id }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        self.cancel
            .state()
            .watchers
            .retain(|(id, _)| *id != self.id);
    }
}

impl fmt::Debug for Cancel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cancel")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}
