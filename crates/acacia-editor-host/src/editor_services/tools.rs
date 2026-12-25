use std::collections::HashSet;
use std::rc::Rc;

use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint};
use acacia_editor::state::ConsoleEntry;

use super::EditorServices;
use crate::managed_editor::{self, ExtensionProvider};
use crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST;
use acacia_editor_protocol::viewport::{ToolPointerButton, ToolShape};

mod invocations;

/// The declared tool its extension session was last told is active.
#[derive(Default)]
pub(super) struct ExtensionTool {
    /// The id its extension session has active; `None` while a built-in tool
    /// is active.
    active: Option<String>,
    /// Whether the active tool holds the pointer until it is released.
    captured: Option<ToolPointerButton>,
    /// Undo scopes opened by a captured gesture may span its callbacks.
    operation_scope_depth: Option<usize>,
    /// What the active tool last drew.
    shapes: Vec<ToolShape>,
    /// Validation errors already reported for this extension load.
    reported: HashSet<String>,
}

impl ExtensionTool {
    fn accept_shapes(&mut self, id: &str, shapes: Vec<ToolShape>) -> (Vec<ToolShape>, Vec<String>) {
        let mut valid = Vec::with_capacity(shapes.len());
        let mut errors = Vec::new();
        for shape in shapes {
            match shape.validate() {
                Ok(()) => valid.push(shape),
                Err(error) => {
                    let message = format!("Editor tool '{id}' drew an invalid shape: {error}");
                    if self.reported.insert(message.clone()) {
                        errors.push(message);
                    }
                }
            }
        }
        (valid, errors)
    }
}

impl EditorServices {
    pub fn activate_tool(&self, id: &str) -> EditorCommandResult {
        let snapshot = self.session.borrow().snapshot();
        let Some(tool) = snapshot.tools.get(id) else {
            return self.session.borrow_mut().activate_tool(id);
        };
        let dimension = snapshot.tool_dimension(self.render.viewport_view_state().0.index());
        if !tool.supports_dimension(dimension) {
            return self.refuse_tool_activation(format!("Editor tool '{id}' is not available for {dimension}."));
        }
        if tool.id.builtin().is_none() {
            let available = self
                .extension_tool_provider(id)
                .and_then(|provider| self.invoke_tool_available(provider, id));
            match available {
                Ok(true) => {}
                Ok(false) => {
                    return self.refuse_tool_activation(format!("Editor tool '{id}' is not available."));
                }
                Err(error) => {
                    return self.refuse_tool_activation(format!("Editor tool '{id}' could not activate: {error}"));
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

    /// Bring the extension session's active tool in line with the editor's.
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
            tool.captured = None;
            tool.active.take()
        };
        if let Some(previous) = previous
            && let Err(error) = self.invoke_tool_activation(&previous, false)
        {
            self.report_tool_error(format!(
                "Editor tool '{previous}' failed while it was deactivated: {error}"
            ));
        }
        self.finish_tool_operation_scope("the declared tool deactivated");
        self.set_tool_shapes(Vec::new());
        if let Some(id) = target {
            self.activate_extension_tool(&id);
        }
        self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        true
    }

    fn activate_extension_tool(self: &Rc<Self>, id: &str) {
        let result = self
            .extension_tool_provider(id)
            .and_then(|_| self.invoke_tool_activation(id, true));
        match result {
            Ok(true) => self.extension_tool.borrow_mut().active = Some(id.to_owned()),
            Ok(false) => {
                self.session.borrow_mut().push_console_entry(ConsoleEntry::info(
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

    fn extension_tool_provider(&self, id: &str) -> Result<ExtensionProvider, String> {
        match self
            .extension_invocations
            .borrow()
            .tool(id)
            .map_err(|error| error.to_string())?
        {
            ExtensionProvider::CoreClr => Ok(ExtensionProvider::CoreClr),
            provider => {
                if self.rust_editor(provider).is_some()
                    && self.call_rust_editor(provider, "hasTool", id.into())?.as_bool() == Some(true)
                {
                    return Ok(provider);
                }
                Err(format!(
                    "Editor tool '{id}' has Rust metadata but no executable Rust tool handler."
                ))
            }
        }
    }

    /// Forget the tool state when new extension code starts: it
    /// has no tool active yet, and the next sync activates the session's.
    pub(super) fn reset_extension_tool(&self) {
        self.set_tool_shapes(Vec::new());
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
        let view = self.render.viewport_tool_view();
        let drawn = {
            let _scope = self.extension_scope();
            self.invoke_tool_draw(&id, &view)
        };
        match drawn {
            Ok(shapes) => {
                let (valid, errors) = self.extension_tool.borrow_mut().accept_shapes(&id, shapes);
                let reported_any = !errors.is_empty();
                for error in errors {
                    self.report_tool_error(error);
                }
                self.set_tool_shapes(valid);
                reported_any || self.route_dispatches.get() != dispatches
            }
            Err(error) => {
                self.tool_failed(&id, "OnDraw", &error);
                true
            }
        }
    }

    /// The declared tool its extension session has active, and whether it
    /// holds the pointer.
    pub(crate) fn active_extension_tool(&self) -> (Option<String>, Option<ToolPointerButton>) {
        let tool = self.extension_tool.borrow();
        (tool.active.clone(), tool.captured)
    }

    pub(crate) fn set_tool_captured(&self, captured: Option<ToolPointerButton>) {
        self.extension_tool.borrow_mut().captured = captured;
    }

    pub(crate) fn begin_tool_operation_scope(&self, depth: usize) {
        self.extension_tool.borrow_mut().operation_scope_depth = Some(depth);
    }

    pub(crate) fn finish_tool_operation_scope(&self, cause: &str) {
        let depth = self.extension_tool.borrow_mut().operation_scope_depth.take();
        if let Some(depth) = depth {
            self.session.borrow_mut().close_operation_scopes(depth, cause);
        }
    }

    /// A tool callback threw: report it and leave Select active.
    pub(crate) fn tool_failed(&self, id: &str, callback: &str, error: &str) {
        self.report_tool_error(format!("Editor tool '{id}' failed in {callback}: {error}"));
        self.give_up_tool();
    }

    /// Leave Select active without telling the extension session: the next
    /// [`Self::sync_active_tool`] does.
    pub(crate) fn give_up_tool(&self) {
        self.extension_tool.borrow_mut().captured = None;
        if self.session.borrow_mut().deactivate_declared_tool() {
            self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    }

    fn set_tool_shapes(&self, shapes: Vec<ToolShape>) {
        let mut tool = self.extension_tool.borrow_mut();
        if tool.shapes != shapes {
            tool.shapes = shapes.clone();
            self.render.set_viewport_tool_shapes(shapes);
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn extension_tool_shapes(&self) -> Vec<ToolShape> {
        self.extension_tool.borrow().shapes.clone()
    }

    fn report_tool_error(&self, error: String) {
        self.session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::error(error, "toolbar"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_tool_shapes_are_dropped_and_reported_once_while_valid_shapes_pass() {
        let mut tool = ExtensionTool::default();
        let valid = ToolShape::Line {
            from: [0.0; 3],
            to: [1.0, 0.0, 0.0],
            color: [1.0; 4],
            overlay: true,
        };
        let invalid = ToolShape::ScreenSquare {
            at: [0.0; 3],
            pixels: -2.0,
            color: [1.0; 4],
        };
        let (kept, errors) = tool.accept_shapes("fixture.tool", vec![invalid.clone(), valid.clone()]);
        assert_eq!(kept, vec![valid.clone()]);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("fixture.tool"));

        let (kept_again, errors_again) = tool.accept_shapes("fixture.tool", vec![invalid, valid.clone()]);
        assert_eq!(kept_again, vec![valid]);
        assert!(errors_again.is_empty(), "{errors_again:?}");
    }
}
