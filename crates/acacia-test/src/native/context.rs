use super::TestInput;
use super::TestPhase;
use super::instances::{InstanceStates, TestInstance};
use crate::{FailureKind, TestCommand, TestFailure, TestInstanceEvent, TestInstanceSpec};
use acacia_script_host::reference::NodeId;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

pub trait TestValue: crate::engine::TestValueSeal {}

impl<T: crate::engine::TestValueSeal + ?Sized> TestValue for T {}

#[derive(Default)]
pub struct TestFixture {
    aliases: BTreeMap<String, NodeId>,
}

impl TestFixture {
    #[track_caller]
    pub fn node(&self, alias: &str) -> Result<NodeId, TestFailure> {
        self.aliases
            .get(alias)
            .copied()
            .ok_or_else(|| TestFailure::assertion(format!("unknown fixture node alias: {alias}")))
    }
}

pub struct TestContext {
    pub input: TestInput,
    pub fixture: TestFixture,
    pub(crate) phase: TestPhase,
    pub(crate) frame: u64,
    pub(crate) fixed_tick: u64,
    commands: CommandQueue,
    instances: InstanceStates,
    pub(crate) editor_host: Option<super::EditorRouteCallback>,
    event_probes: Vec<Box<dyn super::events::CaptureEvents>>,
}

impl TestContext {
    pub fn ui_element(&self, canvas: impl Into<String>, authored_id: impl Into<String>) -> super::TestUIElement {
        super::TestUIElement::new(crate::UITestTarget::fixture(canvas, authored_id), self.commands.clone())
    }

    pub fn ui_window(&self, window: impl Into<crate::TestWindow>) -> super::TestUIWindow {
        super::TestUIWindow::new(window.into(), self.commands.clone())
    }

    pub(crate) fn drain_commands(&mut self) -> Vec<TestCommand> {
        std::mem::take(&mut *self.commands.0.borrow_mut())
    }
    pub(crate) fn new(aliases: BTreeMap<String, NodeId>) -> Self {
        let commands = CommandQueue::default();
        Self {
            fixture: TestFixture { aliases },
            input: TestInput::new(commands.clone()),
            frame: 0,
            fixed_tick: 0,
            phase: TestPhase::Update,
            commands,
            instances: InstanceStates::default(),
            editor_host: None,
            event_probes: Vec::new(),
        }
    }
    pub fn phase(&self) -> TestPhase {
        self.phase
    }

    pub(crate) fn invoke_editor_route(
        &self,
        api: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, TestFailure> {
        let host = self
            .editor_host
            .as_ref()
            .ok_or_else(|| TestFailure::new(FailureKind::Capability, "editor routes require an Editor test host"))?;
        host(api, arguments)
    }

    pub(crate) fn push_observation(&mut self, name: String, value: serde_json::Value) {
        self.commands.push(TestCommand::Observe { name, value });
    }

    pub(crate) fn push_snapshot(
        &mut self,
        name: String,
        value: serde_json::Value,
        tolerance: crate::SnapshotTolerance,
        source: crate::SourceLocation,
    ) {
        self.commands.push(TestCommand::MatchSnapshot {
            name,
            value,
            tolerance,
            source: Some(source),
        });
    }

    pub(crate) fn push_begin_measure(
        &mut self,
        name: String,
        options: crate::MeasureOptions,
        budget: Option<crate::MeasureBudget>,
        source: crate::SourceLocation,
    ) {
        self.commands.push(TestCommand::BeginMeasure {
            name,
            options,
            budget,
            source: Some(source),
        });
    }
    pub fn watch_events<E: acacia_ecs::Event + Clone>(
        &mut self,
        cx: &acacia_script_host::ctx::ScriptCtx<'_>,
    ) -> super::EventProbe<E> {
        use super::events::CaptureEvents;
        let probe = super::EventProbe::new();
        probe.capture(cx, self.frame, self.fixed_tick);
        self.event_probes.push(Box::new(probe.clone()));
        probe
    }

    pub(crate) fn capture_events(&self, cx: &acacia_script_host::ctx::ScriptCtx<'_>) {
        for probe in &self.event_probes {
            probe.capture(cx, self.frame, self.fixed_tick);
        }
    }

    pub(crate) fn stop_event_capture(&mut self, cx: &acacia_script_host::ctx::ScriptCtx<'_>) {
        self.capture_events(cx);
        self.event_probes.clear();
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn fixed_tick(&self) -> u64 {
        self.fixed_tick
    }
    pub fn observe<T: TestValue>(&mut self, name: impl Into<String>, value: T) -> Result<(), TestFailure> {
        let value = value
            .to_test_json()
            .map_err(|error| TestFailure::new(FailureKind::Script, format!("cannot serialize observation: {error}")))?;
        self.push_observation(name.into(), value);
        Ok(())
    }

    pub fn expect_log(&mut self, message: impl Into<String>, count: u32) {
        self.commands.push(TestCommand::ExpectLog {
            message: message.into(),
            count,
        });
    }

    #[track_caller]
    pub fn match_snapshot<T: TestValue>(
        &mut self,
        name: impl Into<String>,
        value: T,
        tolerance: crate::SnapshotTolerance,
    ) -> Result<(), TestFailure> {
        tolerance
            .validate()
            .map_err(|error| TestFailure::assertion(error.to_string()))?;
        let value = value.to_test_json().map_err(|error| {
            TestFailure::new(FailureKind::Script, format!("cannot serialize selected state: {error}"))
        })?;
        let caller = std::panic::Location::caller();
        self.push_snapshot(
            name.into(),
            value,
            tolerance,
            crate::SourceLocation {
                file: caller.file().into(),
                line: caller.line(),
            },
        );
        Ok(())
    }

    pub fn attach_text(&mut self, name: impl Into<String>, text: impl Into<String>) {
        self.commands.push(TestCommand::AttachText {
            name: name.into(),
            text: text.into(),
        });
    }

    #[track_caller]
    pub fn capture_frame(
        &mut self,
        name: impl Into<String>,
        compare: Option<crate::ImageTolerance>,
    ) -> Result<(), TestFailure> {
        if let Some(tolerance) = compare {
            tolerance
                .validate()
                .map_err(|error| TestFailure::assertion(error.to_string()))?;
        }
        let caller = std::panic::Location::caller();
        self.commands.push(TestCommand::CaptureFrame {
            name: name.into(),
            compare,
            source: Some(crate::SourceLocation {
                file: caller.file().into(),
                line: caller.line(),
            }),
        });
        Ok(())
    }

    /// Start a game of the project beside the test's own, as a process of its
    /// own that ends with the test. The runner starts it before the next frame;
    /// a server tells the address it bound through
    /// [`TestInstance::wait_launch_value`]. A name that a running game of the
    /// test has is refused here, and the runner fails a test that starts more
    /// games at one time than `max_instances` of its options allows.
    #[track_caller]
    pub fn spawn_instance(&mut self, spec: TestInstanceSpec) -> Result<TestInstance, TestFailure> {
        self.instances.start(&spec.name, spec.role)?;
        let caller = std::panic::Location::caller();
        let name = spec.name.clone();
        self.commands.push(TestCommand::SpawnInstance {
            spec,
            source: Some(crate::SourceLocation {
                file: caller.file().into(),
                line: caller.line(),
            }),
        });
        Ok(TestInstance::new(name, self.instances.clone(), self.commands.clone()))
    }

    /// The game `name` beside the test: one it started, or one of its Play
    /// plan. `None` for a name the test has not heard of.
    pub fn get_instance(&self, name: &str) -> Option<TestInstance> {
        self.instances.role(name)?;
        Some(TestInstance::new(
            name.to_owned(),
            self.instances.clone(),
            self.commands.clone(),
        ))
    }

    pub(crate) fn deliver_instances(&mut self, events: Vec<TestInstanceEvent>) {
        self.instances.deliver(events);
    }

    pub(crate) fn instances_settled(&self) -> bool {
        self.instances.settled()
    }

    pub fn attach_file(&mut self, name: impl Into<String>, path: impl Into<String>) {
        self.commands.push(TestCommand::AttachFile {
            name: name.into(),
            path: path.into(),
        });
    }
}

impl Default for TestContext {
    fn default() -> Self {
        Self::new(BTreeMap::new())
    }
}

/// The commands of a test that its host has yet to take.
#[derive(Clone, Default)]
pub(super) struct CommandQueue(Rc<RefCell<Vec<TestCommand>>>);
impl CommandQueue {
    pub(super) fn push(&self, command: TestCommand) {
        self.0.borrow_mut().push(command);
    }
}
