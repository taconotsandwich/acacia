use std::{
    io,
    sync::{Condvar, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

pub(super) const PROCESS_REGISTRY_CAPACITY: usize = 512;

pub(crate) fn automatic_process_capacity() -> usize {
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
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
        .get_or_init(|| ProcessSupervisor::new(automatic_process_capacity()))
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
mod tests {
    use std::sync::{mpsc, Arc};
    use std::thread;

    use super::*;

    fn wait_for_queued_waiters(supervisor: &ProcessSupervisor, expected: u64) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while supervisor.queued_waiters() != expected {
            assert!(
                Instant::now() < deadline,
                "process supervisor did not enqueue {expected} waiter(s)"
            );
            thread::yield_now();
        }
    }

    #[test]
    fn process_supervisor_admits_capacity_before_queueing() {
        let supervisor = Arc::new(ProcessSupervisor::new(2));
        let first = supervisor.acquire().unwrap();
        let second = supervisor.acquire().unwrap();
        let waiter_supervisor = Arc::clone(&supervisor);
        let (acquired_tx, acquired_rx) = mpsc::channel();
        let waiter = thread::spawn(move || {
            let _slot = waiter_supervisor.acquire().unwrap();
            acquired_tx.send(()).unwrap();
        });
        wait_for_queued_waiters(&supervisor, 1);
        assert!(acquired_rx.try_recv().is_err());

        drop(first);
        acquired_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(second);
        waiter.join().unwrap();
    }

    #[test]
    fn process_supervisor_serves_queued_waiters_fifo_at_capacity() {
        let supervisor = Arc::new(ProcessSupervisor::new(2));
        let first = supervisor.acquire().unwrap();
        let second = supervisor.acquire().unwrap();
        let (acquired_tx, acquired_rx) = mpsc::channel();
        let mut waiters = Vec::new();

        for expected in 0..6 {
            let waiter_supervisor = Arc::clone(&supervisor);
            let acquired_tx = acquired_tx.clone();
            waiters.push(thread::spawn(move || {
                let _slot = waiter_supervisor.acquire().unwrap();
                acquired_tx.send(expected).unwrap();
            }));
            wait_for_queued_waiters(&supervisor, expected + 1);
        }
        drop(acquired_tx);
        drop(first);

        for expected in 0..6 {
            assert_eq!(
                acquired_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
                expected
            );
        }
        drop(second);
        for waiter in waiters {
            waiter.join().unwrap();
        }
    }

    #[test]
    fn process_supervisor_taint_wakes_waiters_while_siblings_release() {
        let supervisor = Arc::new(ProcessSupervisor::new(2));
        let mut failing = supervisor.acquire().unwrap();
        let sibling = supervisor.acquire().unwrap();
        let waiter_supervisor = Arc::clone(&supervisor);
        let (result_tx, result_rx) = mpsc::channel();
        let waiter = thread::spawn(move || {
            let result = waiter_supervisor
                .acquire()
                .map(|_| ())
                .map_err(|error| error.to_string());
            result_tx.send(result).unwrap();
        });
        wait_for_queued_waiters(&supervisor, 1);

        failing.taint(&io::Error::other("test cleanup proof failed"));
        let error = result_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap_err();
        assert!(error.contains("tainted"), "{error}");
        assert!(error.contains("test cleanup proof failed"), "{error}");
        drop(sibling);
        waiter.join().unwrap();
        let later_error = supervisor
            .acquire()
            .err()
            .expect("tainted supervisor must reject later acquisitions");
        assert!(later_error.to_string().contains("tainted"));
    }
}
