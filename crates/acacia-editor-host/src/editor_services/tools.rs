use std::rc::Rc;

use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint};
use acacia_editor::state::ConsoleEntry;

use super::EditorServices;
use crate::managed_editor::{self, ExtensionProvider};
use crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST;
use crate::viewport_contract::GizmoLine;

/// The declared tool the managed session was last told is active.
#[derive(Default)]
pub(super) struct ExtensionTool {
    /// The id the managed session has active; `None` while a built-in tool
    /// is active.
    active: Option<String>,
    /// Whether the active tool holds the pointer until it is released.
    captured: bool,
    /// What the active tool last drew.
    lines: Vec<GizmoLine>,
}

impl EditorServices {
    pub fn activate_tool(&self, id: &str) -> EditorCommandResult {
        let snapshot = self.session.borrow().snapshot();
        let Some(tool) = snapshot.tools.get(id) else {
            return self.session.borrow_mut().activate_tool(id);
        };
        let dimension = snapshot.tool_dimension(self.render.viewport_view_state().0.index());
        if !tool.supports_dimension(dimension) {
            return self.refuse_tool_activation(format!(
                "Editor tool '{id}' is not available for {dimension}."
            ));
        }
        if tool.id.builtin().is_none() {
            let available = self.extension_tool_provider(id).and_then(|()| {
                managed_editor::tool_available(id).map_err(|error| error.to_string())
            });
            match available {
                Ok(true) => {}
                Ok(false) => {
                    return self
                        .refuse_tool_activation(format!("Editor tool '{id}' is not available."))
                }
                Err(error) => {
                    return self.refuse_tool_activation(format!(
                        "Editor tool '{id}' could not activate: {error}"
                    ))
                }
            }
        }
        let result = self.session.borrow_mut().activate_tool(id);
        if result.is_success() {
            self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
        result
    }

    fn refuse_tool_activation(&self, message: String) -> EditorCommandResult {
        self.session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::warn(&message, "toolbar"));
        EditorCommandResult::failed(
            message,
            "toolbar",
            EditorCommandErrorKind::Validation,
            vec![EditorRefreshHint::Console],
        )
    }

    /// Bring the managed session's active tool in line with the session's.
    /// A tool whose component target the selection no longer holds gives
    /// way to Select first. Changing tools tells the old one it will be
    /// deactivated and runs the new one's `OnActivated`, which may change
    /// the session. Returns whether anything changed.
    pub fn sync_active_tool(self: &Rc<Self>) -> bool {
        let settled = self.session.borrow_mut().settle_declared_tool();
        let target = {
            let session = self.session.borrow();
            let id = session.active_tool();
            id.builtin().is_none().then(|| id.as_str().to_owned())
        };
        if target == self.extension_tool.borrow().active {
            return settled;
        }
        let _scope = self.extension_scope();
        let previous = {
            let mut tool = self.extension_tool.borrow_mut();
            tool.captured = false;
            tool.active.take()
        };
        if let Some(previous) = previous {
            if let Err(error) = managed_editor::activate_tool("") {
                self.report_tool_error(format!(
                    "Editor tool '{previous}' failed while it was deactivated: {error}"
                ));
            }
        }
        match target {
            Some(id) => self.activate_extension_tool(&id),
            None => self.set_tool_lines(Vec::new()),
        }
        self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        true
    }

    fn activate_extension_tool(self: &Rc<Self>, id: &str) {
        let result = self
            .extension_tool_provider(id)
            .and_then(|()| managed_editor::activate_tool(id).map_err(|error| error.to_string()));
        match result {
            Ok(true) => self.extension_tool.borrow_mut().active = Some(id.to_owned()),
            Ok(false) => {
                self.session
                    .borrow_mut()
                    .push_console_entry(ConsoleEntry::info(
                        format!("Editor tool '{id}' is not available, so Select is active."),
                        "toolbar",
                    ));
                self.give_up_tool();
            }
            Err(error) => {
                self.report_tool_error(format!("Editor tool '{id}' could not activate: {error}"));
                self.give_up_tool();
            }
        }
    }

    fn extension_tool_provider(&self, id: &str) -> Result<(), String> {
        match self.extension_invocations.borrow().tool(id)? {
            ExtensionProvider::CoreClr => Ok(()),
            ExtensionProvider::Rust => Err(format!(
                "Editor tool '{id}' has Rust metadata but no executable Rust tool handler."
            )),
        }
    }

    /// Forget the managed tool state when a new managed session starts: it
    /// has no tool active yet, and the next sync activates the session's.
    pub(super) fn reset_extension_tool(&self) {
        self.set_tool_lines(Vec::new());
        *self.extension_tool.borrow_mut() = ExtensionTool::default();
    }

    /// Run the active tool's `OnDraw` when the world viewport is about to
    /// draw a frame, and show what it drew. Returns whether the session
    /// changed: a route the tool called, or the tool failing.
    pub fn draw_extension_tool(self: &Rc<Self>) -> bool {
        let Some(id) = self.extension_tool.borrow().active.clone() else {
            return false;
        };
        if !self.render.viewport_frame_requested() {
            return false;
        }
        let dispatches = self.route_dispatches.get();
        let drawn = {
            let _scope = self.extension_scope();
            managed_editor::draw_tool()
        };
        match drawn {
            Ok(lines) => {
                self.set_tool_lines(lines);
                self.route_dispatches.get() != dispatches
            }
            Err(error) => {
                self.tool_failed(&id, "OnDraw", &error.to_string());
                true
            }
        }
    }

    /// The declared tool the managed session has active, and whether it
    /// holds the pointer.
    pub(crate) fn active_extension_tool(&self) -> (Option<String>, bool) {
        let tool = self.extension_tool.borrow();
        (tool.active.clone(), tool.captured)
    }

    pub(crate) fn set_tool_captured(&self, captured: bool) {
        self.extension_tool.borrow_mut().captured = captured;
    }

    /// A tool callback threw: report it and leave Select active.
    pub(crate) fn tool_failed(&self, id: &str, callback: &str, error: &str) {
        self.report_tool_error(format!("Editor tool '{id}' failed in {callback}: {error}"));
        self.give_up_tool();
    }

    /// Leave Select active without telling the managed session: the next
    /// [`Self::sync_active_tool`] does.
    pub(crate) fn give_up_tool(&self) {
        self.extension_tool.borrow_mut().captured = false;
        if self.session.borrow_mut().deactivate_declared_tool() {
            self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    fn set_tool_lines(&self, lines: Vec<GizmoLine>) {
        let mut tool = self.extension_tool.borrow_mut();
        if tool.lines != lines {
            tool.lines = lines.clone();
            self.render.set_viewport_tool_lines(lines);
        }
    }

    #[cfg(test)]
    pub(crate) fn extension_tool_lines(&self) -> Vec<GizmoLine> {
        self.extension_tool.borrow().lines.clone()
    }

    fn report_tool_error(&self, error: String) {
        self.session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::error(error, "toolbar"));
    }
}
