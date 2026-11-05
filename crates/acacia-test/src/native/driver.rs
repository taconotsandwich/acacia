use super::{ScriptTest, TEST_REGISTRATIONS, TestContext, TestPhase, TestStep};
use crate::{FailureKind, TestCommand, TestDescriptor, TestFailure, TestOptions, TestStatus};
use acacia_ecs::Entity;
use acacia_script_rs::{FixedUpdate, NodeRef, OnDestroy, ScriptCtx, Update, script};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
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
    torn_down: bool,
    wait: Option<(TestPhase, u64)>,
    cancel_requested: bool,
}

thread_local! {
    static ACTIVE: RefCell<Option<ActiveTest>> = const { RefCell::new(None) };
}

pub fn begin(
    id: &str,
    aliases: BTreeMap<String, NodeRef>,
    options: TestOptions,
) -> Result<TestDescriptor, TestFailure> {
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
            context: TestContext::new(aliases),
            status: TestStatus::Running,
            failures: Vec::new(),
            owner: None,
            started: false,
            torn_down: false,
            wait: None,
            cancel_requested: false,
        });
        super::faults::begin_capture();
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

pub fn install_editor_host(callback: super::EditorRouteCallback) -> Result<(), TestFailure> {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        let test = active
            .as_mut()
            .filter(|test| !test.started)
            .ok_or_else(|| {
                TestFailure::new(
                    FailureKind::Setup,
                    "editor host must be installed before the native case starts",
                )
            })?;
        test.context.editor_host = Some(callback);
        Ok(())
    })
}

pub fn drain_commands() -> Vec<TestCommand> {
    ACTIVE.with(|active| {
        active
            .borrow_mut()
            .as_mut()
            .map(|test| test.context.drain_commands())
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
        super::faults::clear_gameplay_fault_observer();
        Ok(())
    })
}

#[script(execution_order(2147483647))]
#[derive(Clone, Default)]
struct NativeTestDriver;

impl Update for NativeTestDriver {
    fn update(&mut self, cx: &mut ScriptCtx<'_>) {
        dispatch(cx, TestPhase::Update);
    }
}

impl FixedUpdate for NativeTestDriver {
    fn fixed_update(&mut self, cx: &mut ScriptCtx<'_>) {
        dispatch(cx, TestPhase::FixedUpdate);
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
                    test.finish(cx);
                }
            }
        });
    }
}

fn dispatch(cx: &mut ScriptCtx<'_>, phase: TestPhase) {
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
            test.finish(cx);
            return;
        }
        test.owner = Some(cx.entity());
        test.context.phase = phase;
        match cx.resource::<acacia_script_rs::TimeResource>() {
            Some(time) => {
                test.context.frame = time.frame_count;
            }
            _ => {
                if phase == TestPhase::Update {
                    test.context.frame += 1;
                }
            }
        }
        match cx.resource::<acacia_ecs::FixedTimestep>() {
            Some(fixed) => {
                test.context.fixed_tick = fixed.tick_count;
            }
            _ => {
                if phase == TestPhase::FixedUpdate {
                    test.context.fixed_tick += 1;
                }
            }
        }
        let clock = cx
            .resource::<acacia_script_rs::TimeResource>()
            .map(|time| (time.delta_time, time.fixed_delta_time));
        test.context.input.sync_clock(test.context.frame, clock);
        if phase == TestPhase::Update {
            test.context.capture_events(cx);
        }
        if test.cancel_requested {
            test.failures
                .push(TestFailure::new(FailureKind::Canceled, "test canceled"));
            test.finish(cx);
            return;
        }
        if test.context.frame > test.descriptor.options.max_frames {
            test.failures.push(TestFailure::new(
                FailureKind::Timeout,
                "native test exceeded its frame budget",
            ));
            test.finish(cx);
            return;
        }
        if phase == TestPhase::Update {
            if let Err(failure) = test.context.input.pump() {
                test.failures.push(failure);
                test.finish(cx);
                return;
            }
        }
        if !test.started {
            if phase != TestPhase::Update {
                return;
            }
            test.started = true;
            if let Err(mut failure) = guarded(FailureKind::Setup, || {
                test.case.before_each(cx, &mut test.context)
            }) {
                failure.kind = FailureKind::Setup;
                test.failures.push(failure);
                test.finish(cx);
                return;
            }
        } else if !test.ready(phase) {
            return;
        }
        match guarded(FailureKind::Script, || {
            test.case.resume(cx, &mut test.context)
        }) {
            Ok(TestStep::Complete) => test.finish(cx),
            Ok(TestStep::WaitFrames(0) | TestStep::WaitFixedTicks(0)) => {
                test.failures.push(TestFailure::new(
                    FailureKind::Script,
                    "wait count must be greater than zero",
                ));
                test.finish(cx);
            }
            Ok(step) => {
                let (phase, current, count) = match step {
                    TestStep::WaitFrames(count) => (TestPhase::Update, test.context.frame, count),
                    TestStep::WaitFixedTicks(count) => {
                        (TestPhase::FixedUpdate, test.context.fixed_tick, count)
                    }
                    TestStep::Complete => unreachable!(),
                };
                if let Some(target) = current.checked_add(count) {
                    test.wait = Some((phase, target));
                } else {
                    test.failures.push(TestFailure::new(
                        FailureKind::Script,
                        "test wait clock overflow",
                    ));
                    test.finish(cx);
                }
            }
            Err(failure) => {
                test.failures.push(failure);
                test.finish(cx);
            }
        }
    });
}

impl ActiveTest {
    fn ready(&mut self, phase: TestPhase) -> bool {
        match self.wait {
            Some((TestPhase::Update, target)) if phase == TestPhase::Update => {
                self.context.frame >= target
            }
            Some((TestPhase::FixedUpdate, target)) if phase == TestPhase::FixedUpdate => {
                self.context.fixed_tick >= target
            }
            _ => false,
        }
    }

    fn finish(&mut self, cx: &mut ScriptCtx<'_>) {
        if self.torn_down {
            return;
        }
        self.torn_down = true;
        if let Err(failure) = self
            .context
            .input
            .finish(self.cancel_requested || !self.failures.is_empty())
        {
            self.failures.push(failure);
        }
        self.context.phase = TestPhase::Teardown;
        if self.started {
            if let Err(mut failure) = guarded(FailureKind::Teardown, || {
                self.case.after_each(cx, &mut self.context)
            }) {
                failure.kind = FailureKind::Teardown;
                self.failures.push(failure);
            }
        }
        self.failures.extend(super::drain_gameplay_faults());
        if let Err(mut failure) = self.context.input.finish(false) {
            failure.kind = FailureKind::Teardown;
            self.failures.push(failure);
        }
        for failure in &mut self.failures {
            failure.frame.get_or_insert(self.context.frame);
            failure.fixed_tick.get_or_insert(self.context.fixed_tick);
        }
        self.context.stop_event_capture(cx);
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
