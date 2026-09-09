use super::{ScriptTest, TestContext, TEST_REGISTRATIONS};
use crate::{FailureKind, TestCommand, TestDescriptor, TestFailure, TestOptions, TestStatus};
use acacia_ecs::Entity;
use acacia_script_rs::{script, OnDestroy, ScriptCtx, Update};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    panic::{catch_unwind, AssertUnwindSafe},
};

pub const NATIVE_TEST_DRIVER_NAME: &str = "acacia_test::NativeTestDriver";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct NativeTestSnapshot {
    pub id: String,
    pub status: TestStatus,
    pub frames: u64,
    pub fixed_ticks: u64,
    pub failures: Vec<TestFailure>,
}

struct ActiveTest {
    descriptor: TestDescriptor,
    case: Box<dyn ScriptTest>,
    context: TestContext,
    status: TestStatus,
    failures: Vec<TestFailure>,
    owner: Option<Entity>,
    started: bool,
    cancel_requested: bool,
}

thread_local! {
    static ACTIVE: RefCell<Option<ActiveTest>> = const { RefCell::new(None) };
}

pub fn begin(id: &str, options: TestOptions) -> Result<TestDescriptor, TestFailure> {
    super::discover()?;
    options
        .validate()
        .map_err(|message| TestFailure::new(FailureKind::Setup, message))?;
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        if active
            .as_ref()
            .is_some_and(|test| test.status == TestStatus::Running)
        {
            return Err(TestFailure::new(
                FailureKind::Setup,
                "a native test is already running on this engine thread",
            ));
        }
        let registration = TEST_REGISTRATIONS
            .iter()
            .map(|build| build())
            .find(|record| record.descriptor.id == id)
            .ok_or_else(|| {
                TestFailure::new(FailureKind::Setup, format!("unknown native test: {id}"))
            })?;
        let mut descriptor = registration.descriptor;
        descriptor.options = options;
        let case = guarded(FailureKind::Setup, || Ok((registration.create)()))?;
        *active = Some(ActiveTest {
            descriptor: descriptor.clone(),
            case,
            context: TestContext::default(),
            status: TestStatus::Running,
            failures: Vec::new(),
            owner: None,
            started: false,
            cancel_requested: false,
        });
        Ok(descriptor)
    })
}

pub fn snapshot() -> Option<NativeTestSnapshot> {
    ACTIVE.with(|active| {
        active.borrow().as_ref().map(|test| NativeTestSnapshot {
            id: test.descriptor.id.clone(),
            status: test.status,
            frames: test.context.frame,
            fixed_ticks: test.context.fixed_tick,
            failures: test.failures.clone(),
        })
    })
}

pub fn drain_commands() -> Vec<TestCommand> {
    ACTIVE.with(|active| {
        active
            .borrow_mut()
            .as_mut()
            .map(|test| std::mem::take(&mut test.context.commands))
            .unwrap_or_default()
    })
}

pub fn cancel() {
    ACTIVE.with(|active| {
        if let Some(test) = active
            .borrow_mut()
            .as_mut()
            .filter(|test| test.status == TestStatus::Running)
        {
            test.cancel_requested = true;
        }
    });
}

pub fn clear() -> Result<(), TestFailure> {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        if active
            .as_ref()
            .is_some_and(|test| test.status == TestStatus::Running && test.started)
        {
            return Err(TestFailure::new(
                FailureKind::Teardown,
                "cannot clear a running native case before scoped teardown",
            ));
        }
        *active = None;
        Ok(())
    })
}

#[script(execution_order(2147483647))]
#[derive(Clone, Default)]
struct NativeTestDriver;

impl Update for NativeTestDriver {
    fn update(&mut self, cx: &mut ScriptCtx<'_>) {
        ACTIVE.with(|active| {
            let mut active = active.borrow_mut();
            let Some(test) = active
                .as_mut()
                .filter(|test| test.status == TestStatus::Running)
            else {
                return;
            };
            if test.owner.is_some_and(|owner| owner != cx.entity()) {
                test.failures.push(TestFailure::new(
                    FailureKind::Infrastructure,
                    "multiple native test drivers in one session",
                ));
                test.finish();
                return;
            }
            test.owner = Some(cx.entity());
            test.context.frame = cx
                .resource::<acacia_script_rs::TimeResource>()
                .map_or(test.context.frame + 1, |time| time.frame_count);
            test.context.fixed_tick = cx
                .resource::<acacia_ecs::FixedTimestep>()
                .map_or(0, |fixed| fixed.tick_count);
            if test.cancel_requested {
                test.failures
                    .push(TestFailure::new(FailureKind::Canceled, "test canceled"));
            } else {
                test.started = true;
                if let Err(failure) = guarded(FailureKind::Script, || {
                    test.case.resume(cx, &mut test.context)
                }) {
                    test.failures.push(failure);
                }
            }
            test.finish();
        });
    }
}

impl OnDestroy for NativeTestDriver {
    fn on_destroy(&mut self, cx: &mut ScriptCtx<'_>) {
        ACTIVE.with(|active| {
            if let Some(test) = active.borrow_mut().as_mut() {
                if test.status == TestStatus::Running
                    && test.owner.is_none_or(|owner| owner == cx.entity())
                {
                    test.failures.push(if test.cancel_requested {
                        TestFailure::new(FailureKind::Canceled, "test canceled")
                    } else {
                        TestFailure::new(
                            FailureKind::Script,
                            "native test driver was destroyed before completion",
                        )
                    });
                    test.finish();
                }
            }
        });
    }
}

impl ActiveTest {
    fn finish(&mut self) {
        for failure in &mut self.failures {
            failure.frame.get_or_insert(self.context.frame);
            failure.fixed_tick.get_or_insert(self.context.fixed_tick);
        }
        self.status = if self.failures.is_empty() {
            TestStatus::Passed
        } else if self
            .failures
            .iter()
            .all(|failure| failure.kind == FailureKind::Canceled)
        {
            TestStatus::Canceled
        } else {
            TestStatus::Failed
        };
    }
}

fn guarded<T>(
    kind: FailureKind,
    callback: impl FnOnce() -> Result<T, TestFailure>,
) -> Result<T, TestFailure> {
    catch_unwind(AssertUnwindSafe(callback)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| {
                panic
                    .downcast_ref::<&str>()
                    .map(|message| (*message).to_owned())
            })
            .unwrap_or_else(|| {
                "native test callback panicked with a non-string payload".to_owned()
            });
        Err(TestFailure::new(kind, message))
    })
}
