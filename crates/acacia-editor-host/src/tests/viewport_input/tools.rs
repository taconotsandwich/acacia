//! Declared C# tools in the world viewport: the pointer and keys reach the
//! active tool first, and Escape, focus loss and the selection end it.

use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::dock::controller::DockWindow;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::{BuiltinTool, NodeDimension, ToolId};

use crate::editor_services::EditorServices;
use crate::input_focus::InputContext;
use crate::managed_editor::tests::declaration_differential::{MANAGED_TEST_LOCK, managed_editor_dir, write};
use crate::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
};
use crate::test_support::managed_editor::build_fixture_assembly;
use crate::viewport_input::{WorldPointer, WorldPointerPhase};
use acacia_editor_protocol::viewport::{GizmoDepthMode, ToolModifiers, ToolShape};

/// The editor services with the tools of `tool_fixture.cs` installed, and
/// the log the tools write their callbacks to.
struct Tools {
    services: Rc<EditorServices>,
    marker: PathBuf,
    _directory: tempfile::TempDir,
}

impl Tools {
    fn install() -> Self {
        crate::initialize_editor_registry();
        let directory = tempfile::tempdir().unwrap();
        let marker = directory.path().join("tools.txt");
        let source = include_str!("tool_fixture.cs")
            .replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap());
        let assembly = build_fixture_assembly(&managed_editor_dir(), directory.path(), &source);
        let mut session = EditorSession::new();
        assert!(session.new_world(None).is_success());
        session.set_component_manifest(crate::test_support::builtin_manifest_with_camera_3d());
        let services = crate::editor_services::fixture::services_for_session(session);
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
        Self {
            services,
            marker,
            _directory: directory,
        }
    }

    /// The callbacks the tools ran since the last drain.
    fn drain(&self) -> String {
        let value = std::fs::read_to_string(&self.marker).unwrap_or_default();
        write(&self.marker, "");
        value
    }

    fn node(&self, name: &str, components: &[&str]) -> String {
        let (result, id) =
            self.services
                .session()
                .borrow_mut()
                .create_node_with_preset(name, components, NodeDimension::D3);
        assert!(result.is_success(), "{}", result.message);
        id.unwrap()
    }

    fn select(&self, id: &str) {
        let result = self.services.session().borrow_mut().select_node(id);
        assert!(result.is_success(), "{}", result.message);
    }

    fn activate(&self, id: &str) -> EditorCommandResult {
        self.services.session().borrow_mut().activate_tool(id)
    }

    fn active_tool(&self) -> ToolId {
        self.services.session().borrow().active_tool().clone()
    }

    fn pointer(&self, phase: WorldPointerPhase) -> Option<EditorCommandResult> {
        self.services.world_pointer(WorldPointer {
            phase,
            button: "left",
            modifiers: ToolModifiers::default(),
            position: [0.0, 0.0],
            buffer_position: [0.0, 0.0],
        })
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        self.services.shutdown_with_host();
    }
}

fn select_tool() -> ToolId {
    BuiltinTool::Select.into()
}

#[test]
fn active_tool_property_refuses_unavailable_tools_without_deactivating_the_current_tool() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    assert!(tools.activate("fixture.tool.drag").is_success());
    assert!(tools.services.sync_active_tool());
    assert_eq!(tools.drain(), "drag:activated\n");
    let _scope = tools.services.extension_scope();
    let response = tools.services.dispatch(
        &acacia_editor::host::EditorHost::new(),
        crate::render_coordinator::tick::EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
        &acacia_editor_protocol::EditorHostRequest::new("Acacia.Editor.Window.Viewport.ActiveTool")
            .with_argument("id", "world".into())
            .with_argument("value", "fixture.tool.unavailable".into()),
    );
    assert!(!response.is_success(), "{response:?}");
    assert!(
        response.error.as_ref().unwrap().message.contains("is not available"),
        "{response:?}"
    );
    assert_eq!(tools.active_tool().as_str(), "fixture.tool.drag");
    assert!(!tools.services.sync_active_tool());
    assert_eq!(tools.drain(), "");
}

#[test]
fn extension_tool_drag_changes_world_in_the_routed_frame() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    let target = tools.node("Target", &[]);
    tools.select(&target);
    assert!(tools.activate("fixture.tool.drag").is_success());

    // The pointer syncs the managed tool first, so OnActivated runs before
    // the press reaches it.
    assert!(tools.pointer(WorldPointerPhase::Down).is_none());
    assert_eq!(tools.drain(), "drag:activated\ndrag:Down\n");
    assert!(tools.pointer(WorldPointerPhase::Move).is_none());
    assert_eq!(tools.drain(), "drag:Drag\n");
    // The rename the tool routed is in the session before the frame the
    // move requested draws.
    assert_eq!(
        tools.services.session().borrow().snapshot().selected_node_name,
        "dragged 1"
    );
    assert!(tools.services.render().viewport_frame_requested());
    assert!(tools.pointer(WorldPointerPhase::Up).is_none());
    assert_eq!(tools.drain(), "drag:Up\n");
    assert_eq!(
        tools.services.session().borrow().snapshot().selected_node_ids,
        vec![target],
        "a captured press must not reach selection"
    );

    // Keys reach the tool before the viewport's own shortcuts.
    assert!(
        tools
            .services
            .extension_tool_key("Space", true, ToolModifiers::default())
    );
    assert!(
        !tools
            .services
            .extension_tool_key("KeyW", true, ToolModifiers::default())
    );
    assert_eq!(tools.drain(), "drag:key:Space:True\ndrag:key:KeyW:True\n");

    assert!(!tools.services.draw_extension_tool());
    assert_eq!(
        tools.services.extension_tool_shapes(),
        vec![ToolShape::Line {
            from: [0.0, 0.0, 0.0],
            to: [1.0, 0.0, 0.0],
            color: [1.0, 0.0, 0.0, 1.0],
            depth_mode: GizmoDepthMode::Overlay,
        }]
    );
}

#[test]
fn escape_and_focus_loss_deactivate_the_extension_tool() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    assert!(tools.activate("fixture.tool.drag").is_success());
    assert!(tools.services.sync_active_tool());
    assert_eq!(tools.drain(), "drag:activated\n");

    tools.services.escape_world_view();
    assert_eq!(tools.active_tool(), select_tool());
    assert!(tools.services.sync_active_tool());
    assert_eq!(tools.drain(), "drag:key:Escape:True\ndrag:deactivated\n");

    let claim = tools.services.claim_input(DockWindow::Main, InputContext::Viewport);
    assert!(tools.activate("fixture.tool.drag").is_success());
    assert!(tools.services.sync_active_tool());
    assert!(tools.pointer(WorldPointerPhase::Down).is_none());
    assert_eq!(tools.drain(), "drag:activated\ndrag:Down\n");
    tools.services.release_input(&DockWindow::Main, &claim);
    assert_eq!(tools.active_tool(), select_tool());
    assert!(tools.services.sync_active_tool());
    assert_eq!(tools.drain(), "drag:deactivated\n");
    // The press the tool captured ended with it.
    tools.pointer(WorldPointerPhase::Move);
    assert!(tools.drain().is_empty());
    assert!(!tools.services.sync_active_tool());
}

#[test]
fn a_tool_that_handles_escape_stays_active() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    assert!(tools.activate("fixture.tool.escape").is_success());
    assert!(tools.services.sync_active_tool());
    assert_eq!(tools.drain(), "");

    tools.services.escape_world_view();
    assert_eq!(tools.active_tool().as_str(), "fixture.tool.escape");
    assert!(!tools.services.sync_active_tool());
    assert_eq!(tools.drain(), "escape:key:Escape\n");
}

#[test]
fn ignored_pointer_falls_through_to_selection() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    let target = tools.node("Target", &[]);
    tools.select(&target);
    assert!(tools.activate("fixture.tool.ignore").is_success());

    // Nothing is under the pointer, so the click the tool ignores clears
    // the selection on release, as it does with Select: a drag from the
    // press would have been a box selection.
    assert!(tools.pointer(WorldPointerPhase::Down).is_none());
    assert_eq!(
        tools.services.session().borrow().snapshot().selected_node_ids,
        vec![target]
    );
    let result = tools.pointer(WorldPointerPhase::Up);
    assert!(result.is_some_and(|result| result.is_success()));
    assert!(
        tools
            .services
            .session()
            .borrow()
            .snapshot()
            .selected_node_ids
            .is_empty()
    );
    assert_eq!(tools.drain(), "ignore:Down\nignore:Up\n");
    assert_eq!(tools.active_tool(), ToolId::new("fixture.tool.ignore"));
}

#[test]
fn component_tool_follows_selection() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    let plain = tools.node("Plain", &[]);
    let camera = tools.node("Camera", &["Camera3D"]);

    tools.select(&plain);
    let refused = tools.activate("fixture.tool.camera");
    assert!(!refused.is_success());
    assert!(
        refused
            .message
            .contains("needs a selected node with acacia.render3d.Camera3D"),
        "{}",
        refused.message
    );
    assert_eq!(tools.active_tool(), select_tool());

    tools.select(&camera);
    assert!(tools.activate("fixture.tool.camera").is_success());
    assert!(tools.services.sync_active_tool());
    assert_eq!(tools.drain(), "camera:activated\n");

    tools.select(&plain);
    assert!(tools.services.sync_active_tool());
    assert_eq!(tools.active_tool(), select_tool());
    assert_eq!(tools.drain(), "camera:deactivated\n");
    assert!(
        tools
            .services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("so Select is active"))
    );
}

#[test]
fn captured_tool_retains_its_undo_scope_until_release() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    let target = tools.node("Original", &[]);
    tools.select(&target);
    assert!(tools.activate("fixture.tool.scope").is_success());
    tools.services.sync_active_tool();
    let clear = acacia_editor::host::EditorHost::new().dispatch(
        &mut tools.services.session().borrow_mut(),
        acacia_editor_protocol::EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"),
    );
    assert!(clear.is_success(), "{clear:?}");
    tools.pointer(WorldPointerPhase::Down);
    assert_eq!(tools.services.session().borrow().operation_scope_depth(), 1);
    tools.pointer(WorldPointerPhase::Move);
    tools.pointer(WorldPointerPhase::Move);
    assert_eq!(
        tools.services.session().borrow().snapshot().selected_node_name,
        "scoped 2"
    );
    tools.pointer(WorldPointerPhase::Up);
    assert_eq!(tools.services.session().borrow().operation_scope_depth(), 0);
    assert!(tools.services.session().borrow_mut().undo().is_success());
    let snapshot = tools.services.session().borrow().snapshot();
    assert_eq!(snapshot.selected_node_name, "Original");
    assert!(!snapshot.can_undo);
}

#[test]
fn captured_tool_scope_ends_when_focus_is_lost() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    let target = tools.node("Original", &[]);
    tools.select(&target);
    let claim = tools.services.claim_input(DockWindow::Main, InputContext::Viewport);
    assert!(tools.activate("fixture.tool.scope").is_success());
    tools.pointer(WorldPointerPhase::Down);
    tools.pointer(WorldPointerPhase::Move);
    assert_eq!(tools.services.session().borrow().operation_scope_depth(), 1);
    tools.services.release_input(&DockWindow::Main, &claim);
    tools.services.sync_active_tool();
    assert_eq!(tools.services.session().borrow().operation_scope_depth(), 0);
    assert!(tools.services.session().borrow_mut().undo().is_success());
    assert_eq!(
        tools.services.session().borrow().snapshot().selected_node_name,
        "Original"
    );
}

#[test]
fn captured_tool_scope_ends_after_a_callback_failure() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    let target = tools.node("Original", &[]);
    tools.select(&target);
    assert!(tools.activate("fixture.tool.scope").is_success());
    tools.pointer(WorldPointerPhase::Down);
    tools.pointer(WorldPointerPhase::Move);
    assert_eq!(tools.services.session().borrow().operation_scope_depth(), 1);
    tools
        .services
        .extension_tool_key("Delete", true, ToolModifiers::default());
    assert_eq!(tools.active_tool(), select_tool());
    tools.services.sync_active_tool();
    assert_eq!(tools.services.session().borrow().operation_scope_depth(), 0);
    assert!(tools.services.session().borrow_mut().undo().is_success());
    assert_eq!(
        tools.services.session().borrow().snapshot().selected_node_name,
        "Original"
    );
}

#[test]
fn right_drag_keeps_capture_until_the_matching_button_is_released() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = Tools::install();
    let target = tools.node("Original", &[]);
    tools.select(&target);
    assert!(tools.activate("fixture.tool.drag").is_success());
    let pointer = |phase, button| {
        tools.services.world_pointer(WorldPointer {
            phase,
            button,
            modifiers: ToolModifiers::default(),
            position: [0.0, 0.0],
            buffer_position: [0.0, 0.0],
        })
    };
    pointer(WorldPointerPhase::Down, "right");
    assert_eq!(tools.drain(), "drag:activated\ndrag:Down\n");
    pointer(WorldPointerPhase::Move, "");
    assert_eq!(tools.drain(), "drag:Drag\n");
    pointer(WorldPointerPhase::Up, "left");
    assert_eq!(tools.drain(), "");
    pointer(WorldPointerPhase::Move, "");
    assert_eq!(tools.drain(), "drag:Drag\n");
    assert_eq!(
        tools.services.session().borrow().snapshot().selected_node_name,
        "dragged 2"
    );
    pointer(WorldPointerPhase::Up, "right");
    assert_eq!(tools.drain(), "drag:Up\n");
    pointer(WorldPointerPhase::Move, "");
    assert_eq!(tools.drain(), "drag:Move\n");
}
