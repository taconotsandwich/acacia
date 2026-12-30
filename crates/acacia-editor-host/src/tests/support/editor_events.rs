//! Editor code that records what the editor tells it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use acacia_editor_protocol::events::EditorEventKind;

use crate::builds::BuildStage;
use crate::editor_events::{EditorCode, EditorEvent, ManagedProviderCode, PlayModeHook, asset_changes_json};
use crate::import_watcher::ImportedAssetChanges;

/// Editor code that writes down what it hears: each hook with the play
/// mode it ran in, and each event as the JSON the managed code receives. Its
/// validators disable the commands in `disabled`, and it counts the reads.
/// Each build stage it runs is written down as its JSON plus the number of
/// jobs, or null when a session borrow was held; the processors in
/// `build_failures` throw. Each asset postprocess is written down the same
/// way, and the postprocessors in `asset_failures` throw.
pub struct Recorder {
    session: Rc<RefCell<EditorSession>>,
    heard: RefCell<Vec<String>>,
    disabled: RefCell<Vec<String>>,
    pub(crate) menu_reads: Cell<usize>,
    pub(crate) raised_events: Cell<usize>,
    subscribed: Cell<u32>,
    build_failures: RefCell<Vec<String>>,
    asset_failures: RefCell<Vec<String>>,
    fail: bool,
}

impl Recorder {
    pub fn new(session: &Rc<RefCell<EditorSession>>) -> Rc<Self> {
        Rc::new(Self::with_failures(session, false))
    }

    pub(crate) fn with_failures(session: &Rc<RefCell<EditorSession>>, fail: bool) -> Self {
        Self {
            session: Rc::clone(session),
            heard: RefCell::default(),
            disabled: RefCell::default(),
            menu_reads: Cell::new(0),
            raised_events: Cell::new(0),
            subscribed: Cell::new(EditorEventKind::ALL_MASK),
            build_failures: RefCell::default(),
            asset_failures: RefCell::default(),
            fail,
        }
    }

    pub fn take(&self) -> Vec<String> {
        self.heard.take()
    }

    #[cfg(test)]
    pub(crate) fn subscribe(&self, kind: EditorEventKind) {
        self.subscribed.set(self.subscribed.get() | kind.bit());
    }

    #[cfg(test)]
    pub(crate) fn unsubscribe(&self, kind: EditorEventKind) {
        self.subscribed.set(self.subscribed.get() & !kind.bit());
    }

    #[cfg(test)]
    pub(crate) fn unsubscribe_all(&self) {
        self.subscribed.set(0);
    }

    #[cfg(test)]
    pub(crate) fn disable(&self, commands: &[&str]) {
        *self.disabled.borrow_mut() = commands.iter().map(|id| id.to_string()).collect();
    }

    #[cfg(test)]
    pub(crate) fn fail_builds(&self, failures: &[&str]) {
        *self.build_failures.borrow_mut() = failures.iter().map(|failure| failure.to_string()).collect();
    }

    #[cfg(test)]
    pub(crate) fn fail_assets(&self, failures: &[&str]) {
        *self.asset_failures.borrow_mut() = failures.iter().map(|failure| failure.to_string()).collect();
    }

    fn jobs(&self) -> serde_json::Value {
        self.session
            .try_borrow_mut()
            .map_or(serde_json::Value::Null, |session| session.jobs().len().into())
    }
}

impl EditorCode for Recorder {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), crate::editor_events::EditorCodeError> {
        let mode = self.session.borrow().play_session_state().editor_mode_name();
        self.heard.borrow_mut().push(format!("hook {} in {mode}", hook.name()));
        if self.fail {
            return Err(crate::editor_events::EditorCodeError::ExtensionMessage(
                "the hook threw".into(),
            ));
        }
        Ok(())
    }

    fn has_subscribers(&self, kind: EditorEventKind) -> bool {
        (self.subscribed.get() & kind.bit()) != 0
    }

    fn raise(&self, event: &EditorEvent) -> Result<(), crate::editor_events::EditorCodeError> {
        self.raised_events.set(self.raised_events.get() + 1);
        self.heard.borrow_mut().push(event.to_json());
        if self.fail {
            return Err(crate::editor_events::EditorCodeError::ExtensionMessage(
                "the session is gone".into(),
            ));
        }
        Ok(())
    }

    fn disabled_commands(&self) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
        self.menu_reads.set(self.menu_reads.get() + 1);
        if self.fail {
            return Err(crate::editor_events::EditorCodeError::ExtensionMessage(
                "a validator threw".into(),
            ));
        }
        Ok(self.disabled.borrow().clone())
    }

    fn run_build_processors(&self, stage: &BuildStage) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
        let mut heard: serde_json::Value = serde_json::from_str(&stage.to_json()).unwrap();
        heard["jobs"] = self.jobs();
        self.heard.borrow_mut().push(heard.to_string());
        if self.fail {
            return Err(crate::editor_events::EditorCodeError::ExtensionMessage(
                "the session is gone".into(),
            ));
        }
        Ok(self.build_failures.borrow().clone())
    }

    fn run_asset_postprocessors(
        &self,
        changes: &ImportedAssetChanges,
    ) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
        let heard = serde_json::json!({
            "stage": "postprocessAllAssets",
            "changes": asset_changes_json(changes),
            "jobs": self.jobs(),
        });
        self.heard.borrow_mut().push(heard.to_string());
        if self.fail {
            return Err(crate::editor_events::EditorCodeError::ExtensionMessage(
                "the session is gone".into(),
            ));
        }
        Ok(self.asset_failures.borrow().clone())
    }
}

impl ManagedProviderCode for Recorder {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), crate::editor_events::EditorCodeError> {
        EditorCode::run_hooks(self, hook)
    }

    fn has_subscribers(&self, kind: EditorEventKind) -> bool {
        EditorCode::has_subscribers(self, kind)
    }

    fn raise(&self, event: &EditorEvent) -> Result<(), crate::editor_events::EditorCodeError> {
        EditorCode::raise(self, event)
    }

    fn disabled_commands(&self) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
        EditorCode::disabled_commands(self)
    }

    fn run_build_processor(
        &self,
        stage: &BuildStage,
        processor: &str,
    ) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
        let mut heard: serde_json::Value = serde_json::from_str(&stage.to_json()).unwrap();
        heard["processor"] = serde_json::Value::String(processor.to_owned());
        heard["jobs"] = self.jobs();
        self.heard.borrow_mut().push(heard.to_string());
        if self.fail {
            return Err(crate::editor_events::EditorCodeError::ExtensionMessage(
                "the session is gone".into(),
            ));
        }
        Ok(self
            .build_failures
            .borrow()
            .iter()
            .filter(|failure| failure.contains(processor))
            .cloned()
            .collect())
    }

    fn run_asset_postprocessor(
        &self,
        changes: &ImportedAssetChanges,
        processor: &str,
    ) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
        let heard = serde_json::json!({
            "stage": "postprocessAllAssets",
            "processor": processor,
            "changes": asset_changes_json(changes),
            "jobs": self.jobs(),
        });
        self.heard.borrow_mut().push(heard.to_string());
        if self.fail {
            return Err(crate::editor_events::EditorCodeError::ExtensionMessage(
                "the session is gone".into(),
            ));
        }
        Ok(self
            .asset_failures
            .borrow()
            .iter()
            .filter(|failure| failure.contains(processor))
            .cloned()
            .collect())
    }
}
