use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use flume::Receiver;

use crate::core::net::{NetStats, SessionStatus};
use crate::core::transport::EndpointFactory;

#[cfg(feature = "tap")]
use super::budgets::TypedWireBudget;
#[cfg(any(feature = "ffi", feature = "script-replication"))]
use super::RawInboxBudget;
use super::{
    NetCommand, NetDriver, NetRuntimeHandle, RuntimeExecution, RuntimeOwner, RuntimeShared,
};

// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------

impl RuntimeOwner {
    pub(crate) fn pump(&self) {
        if let RuntimeExecution::Local(pumper) = &self.execution {
            let mut guard = pumper.lock().unwrap_or_else(|e| e.into_inner());
            let keep_running = guard.as_mut().map(|pump| pump()).unwrap_or(false);
            if !keep_running {
                *guard = None;
            }
        }
    }

    pub(crate) fn shutdown(&self) -> Result<(), String> {
        let result = self.shutdown_unobserved();
        self.shutdown_failure_observed
            .store(true, Ordering::Release);
        result
    }

    pub(crate) fn shutdown_unobserved(&self) -> Result<(), String> {
        self.shutdown_result
            .get_or_init(|| self.perform_shutdown())
            .clone()
    }

    fn perform_shutdown(&self) -> Result<(), String> {
        let mut failures = Vec::new();
        self.shared
            .shutdown_requested
            .store(true, Ordering::Release);

        match &self.execution {
            RuntimeExecution::Local(_) => {
                if let Err(error) = self.pump_for_shutdown() {
                    failures.push(error);
                }
            }
            RuntimeExecution::Background(join) => {
                if let Some(join) = join.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    if let Err(payload) = join.join() {
                        failures.push(format!(
                            "network driver thread panicked: {}",
                            runtime_panic_message(payload)
                        ));
                    }
                }
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }

    fn pump_for_shutdown(&self) -> Result<(), String> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.pump())).map_err(|payload| {
            if let RuntimeExecution::Local(pumper) = &self.execution {
                *pumper.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            format!(
                "network driver shutdown pump panicked: {}",
                runtime_panic_message(payload)
            )
        })
    }
}

impl Drop for RuntimeOwner {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown_unobserved() {
            if !self.shutdown_failure_observed.load(Ordering::Acquire) {
                tracing::error!(
                    target: "acacia_net",
                    error = %error,
                    "unobserved network runtime shutdown failure"
                );
            }
        }
    }
}

fn runtime_panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "panic with non-string payload".to_string()
    }
}

/// Build an inert runtime. The driver exists immediately so message
/// registration has a stable handle, but no transport endpoint is opened
/// until a `Start` command is pumped.
pub(super) fn create_shared() -> (Arc<RuntimeShared>, Receiver<NetCommand>) {
    let (cmd_tx, cmd_rx) = flume::bounded::<NetCommand>(4096);
    let shared = Arc::new(RuntimeShared {
        cmd_tx,
        shutdown_requested: AtomicBool::new(false),
        decoders: Mutex::new(HashMap::new()),
        inboxes: Mutex::new(HashMap::new()),
        #[cfg(any(feature = "ffi", feature = "script-replication"))]
        raw_inboxes: Mutex::new(HashMap::new()),
        command_bytes: AtomicUsize::new(0),
        typed_inbox_bytes: Arc::new(AtomicUsize::new(0)),
        #[cfg(any(feature = "ffi", feature = "script-replication"))]
        raw_inbox_budget: Arc::new(RawInboxBudget::default()),
        event_buffer: Mutex::new(VecDeque::new()),
        #[cfg(feature = "ffi")]
        ffi_event_buffer: Mutex::new(VecDeque::new()),
        engine_events_dropped: std::sync::atomic::AtomicU64::new(0),
        #[cfg(feature = "ffi")]
        ffi_events_dropped: std::sync::atomic::AtomicU64::new(0),
        stats: Mutex::new(NetStats::default()),
        session: Mutex::new(SessionStatus::default()),
        authoritative_client_id: AtomicU64::new(0),
        authenticated_clients: Mutex::new(HashMap::new()),
        next_engine_id: std::sync::atomic::AtomicU64::new(1),
        #[cfg(feature = "tap")]
        tap: Mutex::new(None),
        #[cfg(feature = "tap")]
        tap_budget: Mutex::new(TypedWireBudget::default()),
    });
    (shared, cmd_rx)
}

pub(crate) fn create(
    factory: EndpointFactory,
    same_thread: bool,
) -> (NetRuntimeHandle, Arc<RuntimeOwner>) {
    let (shared, cmd_rx) = create_shared();
    let handle = NetRuntimeHandle {
        inner: shared.clone(),
    };

    let driver_shared = shared.clone();
    let execution = if same_thread {
        let mut driver = NetDriver::new(factory, cmd_rx, driver_shared);
        let pumper: Box<dyn FnMut() -> bool + Send> = Box::new(move || driver.pump());
        RuntimeExecution::Local(Mutex::new(Some(pumper)))
    } else {
        let join = std::thread::Builder::new()
            .name("acacia-net".into())
            .spawn(move || {
                let mut driver = NetDriver::new(factory, cmd_rx, driver_shared);
                while driver.pump() {
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
            .expect("spawn network thread");
        RuntimeExecution::Background(Mutex::new(Some(join)))
    };
    let owner = Arc::new(RuntimeOwner {
        shared,
        execution,
        shutdown_result: OnceLock::new(),
        shutdown_failure_observed: AtomicBool::new(false),
    });
    (handle, owner)
}
