use acacia_editor_protocol::viewport::{
    ToolModifiers, ToolPointerButton, ToolPointerEvent, ToolPointerPhase, ToolResponse,
};
use std::rc::Rc;

use super::{BoxSelectMode, ViewportPointer};
use crate::editor_services::EditorServices;
use crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST;
use crate::world_view::WorldView;
use acacia_core::GizmoTool;
use acacia_editor::session::EditorCommandResult;
use acacia_editor::state::{BuiltinTool, ToolId};

/// Show the transform gizmo the active tool drives. Select and declared
/// tools show none.
pub fn apply_active_tool(renderer: &mut dyn WorldView, tool: &ToolId) {
    let gizmo = match tool.builtin() {
        Some(BuiltinTool::Move) => Some(GizmoTool::Move),
        Some(BuiltinTool::Rotate) => Some(GizmoTool::Rotate),
        Some(BuiltinTool::Scale) => Some(GizmoTool::Scale),
        Some(BuiltinTool::Select) => None,
        None => match tool.as_str() {
            "universal" => Some(GizmoTool::Universal),
            "rect" => Some(GizmoTool::Rect),
            _ => None,
        },
    };
    renderer.set_gizmo_visible(gizmo.is_some());
    if let Some(gizmo) = gizmo {
        renderer.set_gizmo_tool(gizmo);
    }
}

/// Where a world-viewport pointer event is in its press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldPointerPhase {
    Down,
    Move,
    Up,
}

/// A pointer event over the world viewport, at panel position `position`
/// and render-buffer pixel `buffer_position`.
pub struct WorldPointer<'a> {
    pub phase: WorldPointerPhase,
    pub button: &'a str,
    pub modifiers: ToolModifiers,
    pub position: [f32; 2],
    pub buffer_position: [f32; 2],
}

impl EditorServices {
    /// Route a world-viewport pointer event: to the active declared tool
    /// first, then, when it ignores the event, to selection, the gizmo and
    /// the camera. A tool that captured the pointer gets every event until
    /// the captured button is released.
    pub fn world_pointer(self: &Rc<Self>, pointer: WorldPointer<'_>) -> Option<EditorCommandResult> {
        if self.offer_tool_pointer(&pointer) {
            return None;
        }
        let mut session = self.session().borrow_mut();
        let mut input = self.viewport_input().borrow_mut();
        match pointer.phase {
            WorldPointerPhase::Move => {
                input.move_pointer(&mut session, self.render(), pointer.position, pointer.buffer_position)
            }
            phase => input.pointer_event(
                &mut session,
                self.render(),
                ViewportPointer {
                    button: pointer.button,
                    pressed: phase == WorldPointerPhase::Down,
                    cancelled: false,
                    alt: pointer.modifiers.alt,
                    additive: pointer.modifiers.shift || pointer.modifiers.control,
                    box_select: BoxSelectMode::from_modifiers(pointer.modifiers),
                    position: pointer.position,
                    buffer_position: pointer.buffer_position,
                },
            ),
        }
    }

    /// Whether the active declared tool took `pointer`.
    fn offer_tool_pointer(self: &Rc<Self>, pointer: &WorldPointer<'_>) -> bool {
        self.sync_active_tool();
        let (id, captured_button) = self.active_extension_tool();
        let captured = captured_button.is_some();
        let Some(id) = id else {
            return false;
        };
        if !captured && self.offer_tool_handle_pointer(&id, pointer) {
            return true;
        }
        let pressed_button = match pointer.button {
            "left" => ToolPointerButton::Primary,
            "right" => ToolPointerButton::Secondary,
            "middle" => ToolPointerButton::Middle,
            _ => ToolPointerButton::None,
        };
        let offered = pressed_button != ToolPointerButton::None && !pointer.modifiers.alt;
        let phase = match pointer.phase {
            WorldPointerPhase::Move if captured => ToolPointerPhase::Drag,
            WorldPointerPhase::Up if captured_button == Some(pressed_button) => ToolPointerPhase::Up,
            _ if captured => return true,
            _ if self.viewport_input().borrow().drag_mode().is_some() => return false,
            WorldPointerPhase::Down if offered => ToolPointerPhase::Down,
            WorldPointerPhase::Move => ToolPointerPhase::Move,
            WorldPointerPhase::Up if offered => ToolPointerPhase::Up,
            _ => return false,
        };
        let [x, y] = pointer.buffer_position;
        let (ray_origin, ray_direction) = self.render().viewport_ray(x, y);
        let view = self.render().viewport_tool_view();
        let event = ToolPointerEvent {
            phase,
            button: captured_button.unwrap_or(pressed_button),
            modifiers: pointer.modifiers,
            position: pointer.position,
            ray_origin,
            ray_direction,
            view_projection: view.view_projection,
            view_size: view.size,
        };
        let depth = self.session().borrow().operation_scope_depth();
        let response = {
            let mut scope = self.extension_scope();
            let response = self.invoke_tool_pointer(&id, &event);
            if phase != ToolPointerPhase::Up && (captured || matches!(response, Ok(ToolResponse::Captured))) {
                scope.retain_operation_scopes();
            }
            response
        };
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                self.tool_failed(&id, "OnPointer", &error.to_string());
                return true;
            }
        };
        if !captured && response == ToolResponse::Captured && phase != ToolPointerPhase::Up {
            self.begin_tool_operation_scope(depth);
        }
        if phase == ToolPointerPhase::Up {
            self.finish_tool_operation_scope("the declared tool released the pointer");
        }
        self.set_tool_captured(match (phase, response) {
            (ToolPointerPhase::Up, _) => None,
            (_, ToolResponse::Captured) => Some(event.button),
            _ => captured_button,
        });
        if response == ToolResponse::Ignored {
            return captured;
        }
        self.render().request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        true
    }

    /// Offer a world-viewport key to the active declared tool, by its control
    /// name (`"KeyW"`, `"ShiftLeft"`). Returns whether the tool took it.
    pub fn extension_tool_key(self: &Rc<Self>, key: &str, pressed: bool, modifiers: ToolModifiers) -> bool {
        self.sync_active_tool();
        let Some(id) = self.active_extension_tool().0 else {
            return false;
        };
        let response = {
            let _scope = self.extension_scope();
            self.invoke_tool_key(&id, key, pressed, modifiers)
        };
        match response {
            Ok(ToolResponse::Ignored) => false,
            Ok(_) => {
                self.render().request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                true
            }
            Err(error) => {
                self.tool_failed(&id, "OnKey", &error.to_string());
                true
            }
        }
    }

    /// Escape in the world viewport: cancel an active handle drag first, then
    /// offer Escape to the active declared tool, then cancel the viewport's own
    /// drag in progress. A tool that takes Escape stays active; one that ignores
    /// it leaves for Select, as does a tool whose `OnKey` fails.
    pub fn escape_world_view(self: &Rc<Self>) -> Option<EditorCommandResult> {
        if self.cancel_active_handle_drag() {
            return None;
        }
        let taken = self.extension_tool_key("Escape", true, ToolModifiers::default());
        let result = self
            .viewport_input()
            .borrow_mut()
            .cancel_interaction(&mut self.session().borrow_mut(), self.render());
        if !taken {
            self.give_up_tool();
        }
        result
    }
}
