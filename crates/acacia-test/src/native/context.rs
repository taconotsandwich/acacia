use super::TestInput;
use super::TestPhase;
use crate::{FailureKind, TestCommand, TestFailure};
use acacia_script_rs::NodeRef;
use serde::Serialize;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

#[derive(Default)]
pub struct Fixture {
    aliases: BTreeMap<String, NodeRef>,
}

impl Fixture {
    #[track_caller]
    pub fn node(&self, alias: &str) -> Result<NodeRef, TestFailure> {
        self.aliases
            .get(alias)
            .copied()
            .ok_or_else(|| TestFailure::assertion(format!("unknown fixture node alias: {alias}")))
    }
}

pub struct TestContext {
    pub input: TestInput,
    pub fixture: Fixture,
    pub(crate) phase: TestPhase,
    pub(crate) frame: u64,
    pub(crate) fixed_tick: u64,
    commands: CommandQueue,
    pub(crate) editor_host: Option<super::EditorRouteCallback>,
    event_probes: Vec<Box<dyn super::events::CaptureEvents>>,
}

impl TestContext {
    pub fn ui_element(
        &self,
        canvas: impl Into<String>,
        authored_id: impl Into<String>,
    ) -> super::TestUiElement {
        super::TestUiElement::new(
            crate::UiTestTarget::fixture(canvas, authored_id),
            self.commands.clone(),
        )
    }

    pub fn ui_window(&self, window: impl Into<crate::TestWindow>) -> super::TestUiWindow {
        super::TestUiWindow::new(window.into(), self.commands.clone())
    }

    pub(crate) fn drain_commands(&mut self) -> Vec<TestCommand> {
        std::mem::take(&mut *self.commands.0.borrow_mut())
    }
    pub(crate) fn new(aliases: BTreeMap<String, NodeRef>) -> Self {
        let commands = CommandQueue::default();
        Self {
            fixture: Fixture { aliases },
            input: TestInput::new(commands.clone()),
            frame: 0,
            fixed_tick: 0,
            phase: TestPhase::Update,
            commands,
            editor_host: None,
            event_probes: Vec::new(),
        }
    }
    pub fn phase(&self) -> TestPhase {
        self.phase
    }

    pub fn editor_route(
        &self,
        api: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, TestFailure> {
        let host = self.editor_host.as_ref().ok_or_else(|| {
            TestFailure::new(
                FailureKind::Capability,
                "editor routes require an Editor test host",
            )
        })?;
        host(api, arguments)
    }
    pub fn watch_events<E: acacia_ecs::Event + Clone>(
        &mut self,
        cx: &acacia_script_rs::ScriptCtx<'_>,
    ) -> super::EventProbe<E> {
        use super::events::CaptureEvents;
        let probe = super::EventProbe::new();
        probe.capture(cx, self.frame, self.fixed_tick);
        self.event_probes.push(Box::new(probe.clone()));
        probe
    }

    pub(crate) fn capture_events(&self, cx: &acacia_script_rs::ScriptCtx<'_>) {
        for probe in &self.event_probes {
            probe.capture(cx, self.frame, self.fixed_tick);
        }
    }

    pub(crate) fn stop_event_capture(&mut self, cx: &acacia_script_rs::ScriptCtx<'_>) {
        self.capture_events(cx);
        self.event_probes.clear();
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn fixed_tick(&self) -> u64 {
        self.fixed_tick
    }
    pub fn observe<T: Serialize>(
        &mut self,
        name: impl Into<String>,
        value: T,
    ) -> Result<(), TestFailure> {
        let value = serde_json::to_value(value).map_err(|error| {
            TestFailure::new(
                FailureKind::Script,
                format!("cannot serialize observation: {error}"),
            )
        })?;
        self.commands.push(TestCommand::Observe {
            name: name.into(),
            value,
        });
        Ok(())
    }

    pub fn expect_log(&mut self, message: impl Into<String>, count: u32) {
        self.commands.push(TestCommand::ExpectLog {
            message: message.into(),
            count,
        });
    }

    #[track_caller]
    pub fn match_snapshot<T: Serialize>(
        &mut self,
        name: impl Into<String>,
        value: T,
        tolerance: crate::SnapshotTolerance,
    ) -> Result<(), TestFailure> {
        tolerance.validate().map_err(TestFailure::assertion)?;
        let value = serde_json::to_value(value).map_err(|error| {
            TestFailure::new(
                FailureKind::Script,
                format!("cannot serialize selected state: {error}"),
            )
        })?;
        let caller = std::panic::Location::caller();
        self.commands.push(TestCommand::MatchSnapshot {
            name: name.into(),
            value,
            tolerance,
            source: Some(crate::SourceLocation {
                file: caller.file().into(),
                line: caller.line(),
            }),
        });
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
            tolerance.validate().map_err(TestFailure::assertion)?;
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

#[derive(Clone, Default)]
pub(super) struct CommandQueue(Rc<RefCell<Vec<TestCommand>>>);
impl CommandQueue {
    pub(super) fn push(&self, command: TestCommand) {
        self.0.borrow_mut().push(command);
    }
}
