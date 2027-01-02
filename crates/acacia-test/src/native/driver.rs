use super::{ScriptTest, TEST_REGISTRATIONS, TestContext, TestPhase, TestStep};
use crate::{FailureKind, TestCommand, TestDescriptor, TestFailure, TestOptions, TestStatus};
use acacia_ecs::Entity;
use acacia_script_rs::script::{FixedUpdate, NodeId, OnDestroy, ScriptCtx, Update, script};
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
    wait: Option<Wait>,
    cancel_requested: bool,
}

/// What a case waits for before its body goes on.
enum Wait {
    /// The frame or the fixed tick with this number, in its phase.
    Clock(TestPhase, u64),
    /// The runner's answer about the games beside the test.
    Instances,
}

thread_local! {
    static ACTIVE: RefCell<Option<ActiveTest>> = const { RefCell::new(None) };
}

pub fn begin(id: &str, aliases: BTreeMap<String, NodeId>, options: TestOptions) -> Result<TestDescriptor, TestFailure> {
    super::discover()?;
    options
        .validate()
        .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        if active.as_ref().is_some_and(|test| test.status == TestStatus::Running) {
            return Err(TestFailure::new(
                FailureKind::Setup,
                "a native test is already running on this engine thread",
            ));
        }
        let registration = TEST_REGISTRATIONS
            .iter()
            .map(|build| build())
            .find(|record| record.descriptor.id == id)
            .ok_or_else(|| TestFailure::new(FailureKind::Setup, format!("unknown native test: {id}")))?;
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
        let test = active.as_mut().filter(|test| !test.started).ok_or_else(|| {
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

/// Give the running case what its runner told of the games beside it.
pub fn deliver_instances(events: Vec<crate::TestInstanceEvent>) {
    ACTIVE.with(|active| {
        if let Some(test) = active.borrow_mut().as_mut() {
            test.context.deliver_instances(events);
        }
    });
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
            if let Some(test) = active.borrow_mut().as_mut()
                && test.status == TestStatus::Running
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
        });
    }
}

fn dispatch(cx: &mut ScriptCtx<'_>, phase: TestPhase) {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        let Some(test) = active.as_mut().filter(|test| test.status == TestStatus::Running) else {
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
        match cx.resource::<acacia_script_rs::script::Time>() {
            Some(time) => {
                test.context.frame = time.frame_count();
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
            .resource::<acacia_script_rs::script::Time>()
            .map(|time| (time.delta_time(), time.fixed_delta_time()));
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
        if test.context.frame > u64::from(test.descriptor.options.max_frames) {
            test.failures.push(TestFailure::new(
                FailureKind::Timeout,
                "native test exceeded its frame budget",
            ));
            test.finish(cx);
            return;
        }
        if phase == TestPhase::Update
            && let Err(failure) = test.context.input.pump()
        {
            test.failures.push(failure);
            test.finish(cx);
            return;
        }
        if !test.started {
            if phase != TestPhase::Update {
                return;
            }
            test.started = true;
            if let Err(mut failure) = guarded(FailureKind::Setup, || test.case.before_each(cx, &mut test.context)) {
                failure.kind = FailureKind::Setup;
                test.failures.push(failure);
                test.finish(cx);
                return;
            }
        } else if !test.ready(phase) {
            return;
        }
        match guarded(FailureKind::Script, || test.case.resume(cx, &mut test.context)) {
            Ok(TestStep::Complete) => test.finish(cx),
            Ok(TestStep::WaitInstance) => test.wait = Some(Wait::Instances),
            Ok(TestStep::WaitFrames(count)) => test.wait_for(cx, TestPhase::Update, test.context.frame, count),
            Ok(TestStep::WaitFixedTicks(count)) => {
                test.wait_for(cx, TestPhase::FixedUpdate, test.context.fixed_tick, count);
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
            Some(Wait::Clock(TestPhase::Update, target)) if phase == TestPhase::Update => self.context.frame >= target,
            Some(Wait::Clock(TestPhase::FixedUpdate, target)) if phase == TestPhase::FixedUpdate => {
                self.context.fixed_tick >= target
            }
            Some(Wait::Instances) => phase == TestPhase::Update && self.context.instances_settled(),
            _ => false,
        }
    }

    /// Wait in `phase` until its clock, now at `current`, has gone on by
    /// `count`.
    fn wait_for(&mut self, cx: &mut ScriptCtx<'_>, phase: TestPhase, current: u64, count: u64) {
        let target = match count {
            0 => Err("wait count must be greater than zero"),
            count => current.checked_add(count).ok_or("test wait clock overflow"),
        };
        match target {
            Ok(target) => self.wait = Some(Wait::Clock(phase, target)),
            Err(message) => {
                self.failures.push(TestFailure::new(FailureKind::Script, message));
                self.finish(cx);
            }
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
        if self.started
            && let Err(mut failure) = guarded(FailureKind::Teardown, || self.case.after_each(cx, &mut self.context))
        {
            failure.kind = FailureKind::Teardown;
            self.failures.push(failure);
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

fn guarded<T>(kind: FailureKind, callback: impl FnOnce() -> Result<T, TestFailure>) -> Result<T, TestFailure> {
    catch_unwind(AssertUnwindSafe(callback)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|message| (*message).to_owned()))
            .unwrap_or_else(|| "native test callback panicked with a non-string payload".to_owned());
        Err(TestFailure::new(kind, message))
    })
}
