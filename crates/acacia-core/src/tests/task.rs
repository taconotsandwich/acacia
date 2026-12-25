use alloc::sync::Arc;
use core::cell::Cell;

use super::*;

/// Why a test's operation failed.
#[derive(Debug, PartialEq)]
enum Failure {
    DiskFull,
    NotConfigured,
    Refused,
}

type Outcome = Arc<Mutex<Option<Result<u32, Failure>>>>;

/// A handle whose operation finishes when the test fills its outcome.
struct Pending(Outcome);

impl TaskHandle<u32, Failure> for Pending {
    fn is_done(&self) -> bool {
        self.0.lock().is_some()
    }

    fn try_take(&mut self) -> Option<Result<u32, Failure>> {
        self.0.lock().take()
    }
}

fn pending() -> (Task<u32, Failure>, Outcome) {
    let outcome = Outcome::default();
    (Task::from_handle(Pending(outcome.clone())), outcome)
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn a_task_is_send_and_sync_for_any_send_output() {
    assert_send_sync::<Task<Cell<u8>, Cell<u8>>>();
}

#[test]
fn a_ready_task_is_done_and_hands_back_its_result() {
    let task = Task::<_, Failure>::ready(Ok(5_u32));
    assert!(task.is_done());
    assert_eq!(task.try_take().ok(), Some(Ok(5)));
}

#[test]
fn a_pending_task_hands_itself_back_until_its_operation_finishes() {
    let (task, outcome) = pending();
    assert!(!task.is_done());
    let Err(task) = task.try_take() else {
        panic!("the operation has not finished");
    };

    *outcome.lock() = Some(Err(Failure::DiskFull));
    assert!(task.is_done());
    assert_eq!(task.try_take().ok(), Some(Err(Failure::DiskFull)));
}

#[test]
fn map_runs_once_the_operation_finishes() {
    let (task, outcome) = pending();
    let doubled = task.map(|value| Ok(value * 2));
    assert!(!doubled.is_done());
    let Err(doubled) = doubled.try_take() else {
        panic!("the operation has not finished");
    };

    *outcome.lock() = Some(Ok(21));
    assert!(doubled.is_done());
    assert_eq!(doubled.try_take().ok(), Some(Ok(42)));
}

#[test]
fn map_passes_an_error_through_and_can_fail_itself() {
    let failed = Task::<u32, _>::ready(Err(Failure::NotConfigured))
        .map(|_| -> Result<u32, Failure> { panic!("map never sees a failed operation") });
    assert_eq!(failed.try_take().ok(), Some(Err(Failure::NotConfigured)));

    let refused = Task::ready(Ok(1_u32)).map(|_| Err::<u32, _>(Failure::Refused));
    assert_eq!(refused.try_take().ok(), Some(Err(Failure::Refused)));
}
