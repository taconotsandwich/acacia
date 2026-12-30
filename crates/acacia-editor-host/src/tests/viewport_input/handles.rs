//! Declarative tool handle interaction, snapping, undo scopes, cancellation,
//! error recovery, duplicate id checks, and 2D/3D view isolation.

use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::dock::controller::DockWindow;
use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{NodeDimension, ToolId};
use acacia_editor_protocol::{
    EditorHostRequest, EditorHostValue,
    viewport::{SnapSettings, ToolModifiers},
};
use glam::{Vec2, Vec3};

use crate::editor_services::EditorServices;
use crate::input_focus::InputContext;
use crate::managed_editor::tests::declaration_differential::{MANAGED_TEST_LOCK, managed_editor_dir, write};
use crate::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
};
use crate::test_support::managed_editor::build_fixture_assembly;
use crate::viewport_contract::ViewportViewMode;
use crate::viewport_input::{WorldPointer, WorldPointerPhase};

struct HandleHarness {
    services: Rc<EditorServices>,
    assembly: PathBuf,
    marker: PathBuf,
    _directory: tempfile::TempDir,
}

impl HandleHarness {
    fn install(mode: ViewportViewMode) -> Self {
        crate::initialize_editor_registry();
        let directory = tempfile::tempdir().unwrap();
        let marker = directory.path().join("handles.txt");
        let source = include_str!("handle_fixture.cs")
            .replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap());
        let assembly = build_fixture_assembly(&managed_editor_dir(), directory.path(), &source);
        let mut session = EditorSession::new();
        assert!(session.new_world(None).is_success());
        let services = crate::editor_services::fixture::services_for_session(session);
        services.render().test_views_mut().viewport.resize(800, 600);
        services.render().set_viewport_view_mode(mode);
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
            assembly,
            marker,
            _directory: directory,
        }
    }

    fn drain(&self) -> String {
        let value = std::fs::read_to_string(&self.marker).unwrap_or_default();
        write(&self.marker, "");
        value
    }

    fn clear_undo(&self) {
        let res = EditorHost::new().dispatch(
            &mut self.services.session().borrow_mut(),
            EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"),
        );
        assert!(res.is_success(), "{res:?}");
    }

    fn set_snap(&self, snap: SnapSettings) {
        let res = EditorHost::new().dispatch(
            &mut self.services.session().borrow_mut(),
            EditorHostRequest::new("Acacia.Editor.Window.Viewport.SnapSettings")
                .with_argument("id", "world".into())
                .with_argument("value", EditorHostValue::from_json(serde_json::to_value(snap).unwrap())),
        );
        assert!(res.is_success(), "{res:?}");
    }

    fn create_node(&self, name: &str, dim: NodeDimension) -> String {
        let (res, id) = self
            .services
            .session()
            .borrow_mut()
            .create_node_with_preset(name, &[], dim);
        assert!(res.is_success(), "{}", res.message);
        let id = id.unwrap();
        assert!(self.services.session().borrow_mut().select_node(&id).is_success());
        self.clear_undo();
        id
    }

    fn activate(&self, id: &str) {
        assert!(self.services.session().borrow_mut().activate_tool(id).is_success());
        assert!(self.services.sync_active_tool());
        self.clear_undo();
    }

    fn px(&self, world: Vec3) -> [f32; 2] {
        let cam = self.services.render().viewport_tool_camera_view();
        cam.world_to_screen(world).expect("world point in view").to_array()
    }

    fn pointer(&self, phase: WorldPointerPhase, world: Vec3) {
        let pt = self.px(world);
        self.services.world_pointer(WorldPointer {
            phase,
            button: "left",
            modifiers: ToolModifiers::default(),
            position: pt,
            buffer_position: pt,
        });
    }

    fn node_pos_3d(&self, id: &str) -> Vec3 {
        let session = self.services.session().borrow();
        let node = session.editor_state().selected_node().expect("selected node");
        assert_eq!(node.id, id);
        Vec3::from_array(node.transform_3d_shape().unwrap().0)
    }

    fn node_pos_2d(&self, id: &str) -> Vec2 {
        let res = EditorHost::new().dispatch(
            &mut self.services.session().borrow_mut(),
            EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.GetTransform2D").with_argument("node", id.into()),
        );
        assert!(res.is_success(), "{res:?}");
        let value = serde_json::to_value(res.value.unwrap()).unwrap();
        let pos = value["position"].as_array().unwrap();
        Vec2::new(pos[0].as_f64().unwrap() as f32, pos[1].as_f64().unwrap() as f32)
    }
}

impl Drop for HandleHarness {
    fn drop(&mut self) {
        self.services.shutdown_with_host();
    }
}

#[test]
fn headless_handle_drag_moves_node_suppresses_on_pointer_and_records_one_undo_step() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let h = HandleHarness::install(ViewportViewMode::D3);
    let node = h.create_node("Mover", NodeDimension::D3);
    h.activate("fixture.handles.move3d");
    h.drain();

    // Drag handle 1 across two moves; OnPointer must NOT see Down, Drag, or Up.
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Move, Vec3::new(1.0, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Move, Vec3::new(2.0, 0.5, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(2.0, 0.5, 0.0));

    let log = h.drain();
    assert!(!log.contains("ptr:Down"), "handle press leaked to OnPointer:\n{log}");
    assert!(!log.contains("ptr:Drag"), "handle drag leaked to OnPointer:\n{log}");
    assert!(!log.contains("ptr:Up"), "handle release leaked to OnPointer:\n{log}");
    assert!(log.contains("h:1:Started:"), "{log}");
    assert!(log.contains("h:1:Changed:"), "{log}");
    assert!(log.contains("h:1:Ended:"), "{log}");
    // Overlapping handle 3 must never have activated.
    assert!(!log.contains("h:3:"), "overlapping handle 3 fired:\n{log}");

    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::new(2.0, 0.5, 0.0), 2e-2));
    assert_eq!(h.services.session().borrow().operation_scope_depth(), 0);
    assert_eq!(
        h.services.session().borrow().editor_state().next_undo_label(),
        Some("Move Node Handle")
    );

    // One undo restores the node completely and empties the undo stack.
    assert!(h.services.session().borrow_mut().undo().is_success());
    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::ZERO, 1e-4));
    assert!(!h.services.session().borrow().snapshot().can_undo);

    // Unlabelled handle 2 falls back to active tool display name ("Move Handle 3D").
    h.pointer(WorldPointerPhase::Down, Vec3::new(0.0, 2.0, 0.0));
    h.pointer(WorldPointerPhase::Move, Vec3::new(1.5, 2.0, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(1.5, 2.0, 0.0));
    assert_eq!(
        h.services.session().borrow().editor_state().next_undo_label(),
        Some("Move Handle 3D")
    );
    assert!(h.services.session().borrow_mut().undo().is_success());
    assert!(!h.services.session().borrow().snapshot().can_undo);

    // Click without move on a drag handle leaves zero undo steps.
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Up, Vec3::ZERO);
    assert!(!h.services.session().borrow().snapshot().can_undo);
}

#[test]
fn button_requires_release_inside_and_snapping_follows_settings_and_opt_out() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let h = HandleHarness::install(ViewportViewMode::D3);
    let node = h.create_node("Target", NodeDimension::D3);
    h.activate("fixture.handles.move3d");
    h.drain();

    // Button press inside, release outside -> NO Clicked event.
    h.pointer(WorldPointerPhase::Down, Vec3::new(-2.0, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Move, Vec3::new(-4.0, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(-4.0, 0.0, 0.0));
    let log = h.drain();
    assert!(!log.contains("h:4:Clicked"), "button fired outside:\n{log}");
    assert!(!log.contains("ptr:Down") && !log.contains("ptr:Up"), "{log}");

    // Button press inside, release inside -> Clicked, zero undo steps.
    h.pointer(WorldPointerPhase::Down, Vec3::new(-2.0, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(-2.0, 0.0, 0.0));
    let log = h.drain();
    assert!(log.contains("h:4:Clicked:Button"), "{log}");
    assert!(!h.services.session().borrow().snapshot().can_undo);

    // SnapSettings enabled (move_step = 0.5): handle 1 (snap: true) snaps, handle 2 (snap: false) does not.
    h.set_snap(SnapSettings {
        enabled: true,
        move_step: 0.5,
        rotate_degrees: 15.0,
        scale_step: 0.1,
    });
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Move, Vec3::new(1.3, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(1.3, 0.0, 0.0));
    assert!(
        (h.node_pos_3d(&node).x - 1.5).abs() < 2e-2,
        "expected snapped 1.5, got {:?}",
        h.node_pos_3d(&node)
    );
    assert!(h.services.session().borrow_mut().undo().is_success());

    // Handle 2 opts out (snap: false): dragging 1.3 along X lands at ~1.3, not 1.5.
    h.pointer(WorldPointerPhase::Down, Vec3::new(0.0, 2.0, 0.0));
    h.pointer(WorldPointerPhase::Move, Vec3::new(1.3, 2.0, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(1.3, 2.0, 0.0));
    assert!(
        (h.node_pos_3d(&node).x - 1.3).abs() < 3e-2,
        "expected unsnapped ~1.3, got {:?}",
        h.node_pos_3d(&node)
    );
}

#[test]
fn clamping_in_on_handle_causes_zero_drift() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let h = HandleHarness::install(ViewportViewMode::D3);
    h.activate("fixture.handles.clamp");
    h.drain();

    h.pointer(WorldPointerPhase::Down, Vec3::new(1.0, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Move, Vec3::new(2.0, 0.0, 0.0));
    // Redraw updates the declared handle with the tool's clamped value (1.5).
    h.services.draw_extension_tool();
    h.pointer(WorldPointerPhase::Move, Vec3::new(3.0, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Move, Vec3::new(1.0, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(1.0, 0.0, 0.0));

    let log = h.drain();
    let lines: Vec<&str> = log.lines().collect();
    assert!(lines.iter().any(|l| l.starts_with("clamp:Changed:3.0")), "{log}");
    assert!(lines.iter().any(|l| l.starts_with("clamp:Ended:1.0")), "{log}");
}

#[test]
fn cancel_paths_undo_edits_and_deliver_cancelled_with_start_value() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let h = HandleHarness::install(ViewportViewMode::D3);
    let node = h.create_node("CancelNode", NodeDimension::D3);

    // 1. Escape cancels active drag, undoes edits, delivers Cancelled with start value, keeps tool active.
    h.activate("fixture.handles.move3d");
    h.drain();
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Move, Vec3::new(2.0, 0.0, 0.0));
    assert!(h.node_pos_3d(&node).x > 1.5);
    h.services.escape_world_view();
    let log = h.drain();
    assert!(log.contains("h:1:Cancelled:0.00,0.00,0.00"), "{log}");
    assert!(log.contains("restored:0.00,0.00,0.00"), "{log}");
    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::ZERO, 1e-4));
    assert!(!h.services.session().borrow().snapshot().can_undo);
    assert_eq!(
        h.services.session().borrow().active_tool(),
        &ToolId::new("fixture.handles.move3d")
    );

    // 2. Focus loss undoes edits and delivers Cancelled BEFORE OnWillBeDeactivated.
    let claim = h.services.claim_input(DockWindow::Main, InputContext::Viewport);
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Move, Vec3::new(2.0, 0.0, 0.0));
    h.drain();
    h.services.release_input(&DockWindow::Main, &claim);
    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::ZERO, 1e-4));
    assert!(!h.services.session().borrow().snapshot().can_undo);
    h.services.sync_active_tool();
    let log = h.drain();
    let cancel_pos = log.find("h:1:Cancelled:0.00,0.00,0.00").expect(&log);
    let deact_pos = log.find("deactivated").expect(&log);
    assert!(
        cancel_pos < deact_pos,
        "Cancelled must arrive before OnWillBeDeactivated:\n{log}"
    );

    // 3. Tool change undoes edits and delivers Cancelled BEFORE OnWillBeDeactivated.
    h.activate("fixture.handles.move3d");
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Move, Vec3::new(2.0, 0.0, 0.0));
    h.drain();
    assert!(h.services.activate_tool("select").is_success());
    h.services.sync_active_tool();
    let log = h.drain();
    let cancel_pos = log.find("h:1:Cancelled:0.00,0.00,0.00").expect(&log);
    let deact_pos = log.find("deactivated").expect(&log);
    assert!(
        cancel_pos < deact_pos,
        "Cancelled must arrive before OnWillBeDeactivated:\n{log}"
    );
    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::ZERO, 1e-4));
    assert_eq!(h.services.session().borrow().active_tool(), &ToolId::new("select"));
    assert_eq!(
        h.services.session().borrow().editor_state().next_undo_label(),
        Some("Set tool Select")
    );
    assert!(h.services.session().borrow_mut().undo().is_success());
    assert!(!h.services.session().borrow().snapshot().can_undo);
    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::ZERO, 1e-4));

    // 4. Script reload undoes edits WITHOUT calling the gone tool.
    h.activate("fixture.handles.move3d");
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Move, Vec3::new(2.0, 0.0, 0.0));
    h.drain();
    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(&h.assembly), None, &[], &|_| Ok(()))
        .unwrap();
    h.services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    let log = h.drain();
    assert!(
        !log.contains("Cancelled"),
        "gone tool must not receive Cancelled:\n{log}"
    );
    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::ZERO, 1e-4));
    assert!(!h.services.session().borrow().snapshot().can_undo);

    // 5. Handle disappearing mid-drag undoes edits and delivers Cancelled with start value.
    h.activate("fixture.handles.disappear");
    h.drain();
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Move, Vec3::new(2.0, 0.0, 0.0));
    h.services.draw_extension_tool();
    let log = h.drain();
    assert!(log.contains("vanish:Cancelled:0.00"), "{log}");
    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::ZERO, 1e-4));
    assert!(!h.services.session().borrow().snapshot().can_undo);
}

#[test]
fn exception_in_on_handle_undoes_drag_and_keeps_editor_usable_for_next_drag() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let h = HandleHarness::install(ViewportViewMode::D3);
    let node = h.create_node("ThrowNode", NodeDimension::D3);
    h.activate("fixture.handles.throw");

    // First drag throws inside OnHandle(Changed) after editing node -> undone, 0 undo steps.
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Move, Vec3::new(1.5, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(1.5, 0.0, 0.0));
    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::ZERO, 1e-4));
    assert!(!h.services.session().borrow().snapshot().can_undo);
    assert_eq!(h.services.session().borrow().operation_scope_depth(), 0);
    assert!(
        h.services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Boom in OnHandle"))
    );

    // Next drag works cleanly without reactivating the tool.
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Move, Vec3::new(2.0, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(2.0, 0.0, 0.0));
    assert!(h.node_pos_3d(&node).abs_diff_eq(Vec3::new(2.0, 0.0, 0.0), 2e-2));
    assert!(h.services.session().borrow().snapshot().can_undo);
}

#[test]
fn duplicate_handle_ids_report_error_naming_id_and_views_isolate_2d_and_3d_handles() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    // Duplicate handle id error names the id (777).
    let h3 = HandleHarness::install(ViewportViewMode::D3);
    h3.activate("fixture.handles.duplicate");
    h3.services.draw_extension_tool();
    assert!(
        h3.services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("777")),
        "expected duplicate id 777 in console entries"
    );

    // 2D handle declared in a 3D view is ignored (press falls through to OnPointer).
    let _node3 = h3.create_node("N3", NodeDimension::D3);
    h3.activate("fixture.handles.move3d");
    h3.drain();
    h3.pointer(WorldPointerPhase::Down, Vec3::new(0.0, -2.0, 0.0));
    h3.pointer(WorldPointerPhase::Up, Vec3::new(0.0, -2.0, 0.0));
    let log3 = h3.drain();
    assert!(!log3.contains("h:5:"), "2D handle must be ignored in 3D view:\n{log3}");
    assert!(
        log3.contains("ptr:Down"),
        "press on ignored 2D handle must fall through:\n{log3}"
    );
    drop(h3);

    // In a 2D view: 2D handle works and 3D handle is ignored.
    let h2 = HandleHarness::install(ViewportViewMode::D2);
    let node2 = h2.create_node("N2", NodeDimension::D2);
    h2.activate("fixture.handles.2d");
    h2.drain();

    // 3D handle 41 at (0, 2, 0) must be ignored in 2D view.
    h2.pointer(WorldPointerPhase::Down, Vec3::new(0.0, 2.0, 0.0));
    h2.pointer(WorldPointerPhase::Up, Vec3::new(0.0, 2.0, 0.0));
    let log2 = h2.drain();
    assert!(
        !log2.contains("2d:41:"),
        "3D handle must be ignored in 2D view:\n{log2}"
    );
    assert!(log2.contains("2dptr:Down"), "{log2}");

    // 2D handle 40 moves the 2D node and honors pixel_snap_2d.
    assert!(h2.services.session().borrow_mut().select_node(&node2).is_success());
    h2.clear_undo();
    h2.services.session().borrow_mut().set_pixel_snap_2d(true);
    h2.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h2.pointer(WorldPointerPhase::Move, Vec3::new(1.234, -0.567, 0.0));
    h2.pointer(WorldPointerPhase::Up, Vec3::new(1.234, -0.567, 0.0));
    let moved = h2.node_pos_2d(&node2);
    assert!(
        (moved.x - 1.23).abs() < 1e-2 && (moved.y - (-0.57)).abs() < 1e-2,
        "2d moved={moved:?}"
    );
    assert!(h2.services.session().borrow_mut().undo().is_success());
    assert!(h2.node_pos_2d(&node2).abs_diff_eq(Vec2::ZERO, 1e-4));
}

#[test]
fn click_without_move_leaves_zero_undo_steps_and_preserves_started_selection() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let h = HandleHarness::install(ViewportViewMode::D3);
    let other = h.create_node("Other", NodeDimension::D3);
    let first = h.create_node("First", NodeDimension::D3);
    h.activate("fixture.handles.select_on_start");

    // Clicking a handle without moving when Started makes no edits leaves zero undo steps.
    h.pointer(WorldPointerPhase::Down, Vec3::ZERO);
    h.pointer(WorldPointerPhase::Up, Vec3::ZERO);
    assert!(!h.services.session().borrow().snapshot().can_undo);
    assert_eq!(h.services.session().borrow().snapshot().selected_node_id, first);
    assert_eq!(h.services.session().borrow().operation_scope_depth(), 0);

    // Clicking a handle without moving must keep a selection change made inside OnHandle(Started).
    h.pointer(WorldPointerPhase::Down, Vec3::new(2.0, 0.0, 0.0));
    h.pointer(WorldPointerPhase::Up, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(
        h.services.session().borrow().snapshot().selected_node_id,
        other,
        "selection change made inside OnHandle(Started) must survive release without drag"
    );
    assert_eq!(h.services.session().borrow().operation_scope_depth(), 0);
}
