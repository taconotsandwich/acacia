use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
};

use acacia_ecs::World;
use acacia_script_rs::diagnostics::{install_fault_observer, FaultObserverGuard, ScriptFault};

use crate::{FailureKind, TestFailure};

struct FaultCapture {
    faults: Arc<Mutex<Vec<TestFailure>>>,
    observer: Option<FaultObserverGuard>,
}

thread_local! {
    static CAPTURE: RefCell<Option<FaultCapture>> = const { RefCell::new(None) };
}

pub(crate) fn begin_capture() {
    CAPTURE.with(|capture| {
        *capture.borrow_mut() = Some(FaultCapture {
            faults: Arc::new(Mutex::new(Vec::new())),
            observer: None,
        });
    });
}

pub fn clear_gameplay_fault_observer() {
    CAPTURE.with(|capture| *capture.borrow_mut() = None);
}

pub fn install_gameplay_fault_observer(world: &mut World) -> Result<(), TestFailure> {
    CAPTURE.with(|capture| {
        let mut capture = capture.borrow_mut();
        let capture = capture.get_or_insert_with(|| FaultCapture {
            faults: Arc::new(Mutex::new(Vec::new())),
            observer: None,
        });
        if capture.observer.is_some() {
            return Err(TestFailure::new(
                FailureKind::Setup,
                "the native test already observes a gameplay world",
            ));
        }
        let faults = Arc::clone(&capture.faults);
        capture.observer = Some(install_fault_observer(
            world,
            Arc::new(move |fault| {
                faults
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push(to_failure(fault));
            }),
        ));
        Ok(())
    })
}

pub fn drain_gameplay_faults() -> Vec<TestFailure> {
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        let Some(capture) = capture.as_ref() else {
            return Vec::new();
        };
        let faults = std::mem::take(
            &mut *capture
                .faults
                .lock()
                .unwrap_or_else(|error| error.into_inner()),
        );
        faults
    })
}

fn to_failure(fault: ScriptFault<'_>) -> TestFailure {
    let callback = fault.callback.trait_name();
    let frame = fault
        .frame
        .map(|frame| format!(" at frame {frame}"))
        .unwrap_or_default();
    let mut failure = TestFailure::new(
        FailureKind::Script,
        format!(
            "Rust script `{}` faulted in `{callback}` on entity {}:{}{frame}",
            fault.script_name,
            fault.entity.index(),
            fault.entity.generation(),
        ),
    );
    failure.frame = fault.frame;
    failure.fixed_tick = fault.fixed_tick;
    failure.actual = Some(Box::new(serde_json::json!({
        "script": fault.script_name, "callback": callback,
        "entity": { "index": fault.entity.index(), "generation": fault.entity.generation() },
        "frame": fault.frame, "fixed_tick": fault.fixed_tick, "elapsed_secs": fault.elapsed_secs,
    })));
    failure
}
