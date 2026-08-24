use std::{
    io,
    num::NonZeroUsize,
    sync::{Condvar, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

pub(super) const PROCESS_REGISTRY_CAPACITY: usize = 512;

pub(crate) fn process_capacity(requested: Option<NonZeroUsize>) -> usize {
    requested
        .map(NonZeroUsize::get)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(NonZeroUsize::get)
                .unwrap_or(1)
        })
        .min(PROCESS_REGISTRY_CAPACITY)
}

#[derive(Default)]
struct ProcessSupervisorState {
    active: usize,
    tainted: Option<String>,
    next_ticket: u64,
    serving_ticket: u64,
}

struct ProcessSupervisor {
    capacity: usize,
    state: Mutex<ProcessSupervisorState>,
    available: Condvar,
}

impl ProcessSupervisor {
    const fn new(capacity: usize) -> Self {
        Self {
            capacity,
            state: Mutex::new(ProcessSupervisorState {
                active: 0,
                tainted: None,
                next_ticket: 0,
                serving_ticket: 0,
            }),
            available: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, ProcessSupervisorState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn acquire(&self) -> io::Result<ProcessSlot<'_>> {
        let queued_at = Instant::now();
        let mut state = self.state();
        if let Some(reason) = &state.tainted {
            return Err(supervisor_tainted_error(reason));
        }
        let ticket = state.next_ticket;
        state.next_ticket = state
            .next_ticket
            .checked_add(1)
            .ok_or_else(|| io::Error::other("verifier process supervisor ticket exhausted"))?;

        loop {
            if let Some(reason) = &state.tainted {
                return Err(supervisor_tainted_error(reason));
            }
            if state.active < self.capacity && state.serving_ticket == ticket {
                let next_serving_ticket = state.serving_ticket.checked_add(1).ok_or_else(|| {
                    io::Error::other("verifier process supervisor serving ticket exhausted")
                })?;
                state.active += 1;
                state.serving_ticket = next_serving_ticket;
                let queued_for = queued_at.elapsed();
                drop(state);
                self.available.notify_all();
                return Ok(ProcessSlot {
                    supervisor: self,
                    queued_for,
                    released: false,
                });
            }
            state = self
                .available
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    #[cfg(test)]
    fn queued_waiters(&self) -> u64 {
        let state = self.state();
        state.next_ticket - state.serving_ticket
    }
}

static PROCESS_SUPERVISOR: OnceLock<ProcessSupervisor> = OnceLock::new();

pub(super) fn acquire_process_slot() -> io::Result<ProcessSlot<'static>> {
    PROCESS_SUPERVISOR
        .get_or_init(|| ProcessSupervisor::new(process_capacity(None)))
        .acquire()
}

pub(super) struct ProcessSlot<'a> {
    supervisor: &'a ProcessSupervisor,
    queued_for: Duration,
    released: bool,
}

fn supervisor_tainted_error(reason: &str) -> io::Error {
    io::Error::other(format!("verifier process supervisor is tainted: {reason}"))
}

impl ProcessSlot<'_> {
    pub(super) fn execution_deadline(&self, prequeue_deadline: Instant) -> io::Result<Instant> {
        prequeue_deadline
            .checked_add(self.queued_for)
            .ok_or_else(|| io::Error::other("verifier process execution deadline overflow"))
    }

    pub(super) fn release(&mut self) {
        if self.released {
            return;
        }
        let mut state = self.supervisor.state();
        state.active = state
            .active
            .checked_sub(1)
            .expect("active verifier process count underflow");
        self.released = true;
        drop(state);
        self.supervisor.available.notify_all();
    }

    pub(super) fn taint(&mut self, reason: &io::Error) {
        if self.released {
            return;
        }
        let mut state = self.supervisor.state();
        state.tainted.get_or_insert_with(|| reason.to_string());
        state.active = state
            .active
            .checked_sub(1)
            .expect("active verifier process count underflow");
        self.released = true;
        drop(state);
        self.supervisor.available.notify_all();
    }
}

impl Drop for ProcessSlot<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
#[path = "../../tests/verify/process/supervisor/mod.rs"]
mod tests;
