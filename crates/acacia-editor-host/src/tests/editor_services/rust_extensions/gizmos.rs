use std::io::Write;

use super::*;
use crate::render_coordinator::gizmos::ExtensionGizmos;
use acacia_editor::state::{EditorState, Node};

#[test]
fn native_drawers_paint_authored_targets_without_loading_game_code() {
    crate::initialize_editor_registry();
    let fixture = Fixture::new();
    writeln!(
        std::fs::OpenOptions::new()
            .append(true)
            .open(&fixture.source)
            .unwrap(),
        "{}",
        include_str!("../rust_gizmo_fixture.rs")
    )
    .unwrap();
    fixture.build();
    let selected = "6f1c3a52-6d0e-4f43-9d1a-0b6a3b1e7a02";
    let mut first = Node::new(selected, "Selected");
    first.position = [10.0, 2.0, 0.0];
    first.scripts.insert(
        "game::Turret".into(),
        acacia_binary::Value::Table(
            [("range".into(), acacia_binary::Value::Float(4.0))]
                .into_iter()
                .collect(),
        ),
    );
    let mut other = first.clone();
    other.id = "6f1c3a52-6d0e-4f43-9d1a-0b6a3b1e7a03".into();
    other.position = [10.0, 0.0, 0.0];
    let mut state = EditorState::default();
    state.set_project(
        "rust-editor",
        fixture.project.path().display().to_string(),
        "ready",
    );
    state.new_world("assets/worlds/main.acacia");
    state.set_nodes(vec![first, other]);
    state.select_node(selected);
    let services = crate::editor_services::fixture::services_for_session(
        acacia_editor::session::EditorSession::from_state(state),
    );
    fixture.install(&services);
    let declarations = services.managed_editor.borrow();
    let mut gizmos = ExtensionGizmos::new(
        &declarations.gizmos,
        services.extension_invocations.borrow().gizmos(),
        Box::new(crate::managed_editor::EditorGizmoDrawing::new(
            services
                .rust_editor(crate::managed_editor::ExtensionProvider::Rust)
                .into_iter()
                .collect(),
        )),
    )
    .unwrap();
    drop(declarations);
    let snapshot = services.session().borrow().snapshot();
    let frame = gizmos.draw(&snapshot);
    assert_eq!(frame.lines.len(), 1 + 2 * 12 + 3 * 32);
    assert_eq!(
        frame.lines[0],
        crate::viewport_contract::GizmoLine {
            from: [10.0, 2.0, 0.0],
            to: [14.0, 2.0, 0.0],
            rgba: [255, 0, 0, 255]
        }
    );
    assert_eq!(frame.errors.len(), 1);
    assert!(frame.errors[0].contains("broken fixture gizmo"));
    assert!(gizmos.draw(&snapshot).errors.is_empty());
    assert_eq!(
        fixture
            .calls()
            .iter()
            .filter(|call| call.as_str() == "first:gizmo.aim")
            .count(),
        2
    );
    services.shutdown_with_host();
    // A retained renderer cannot execute retired callbacks.
    let stopped = gizmos.draw(&snapshot);
    assert!(stopped.lines.is_empty());
    assert!(
        stopped
            .errors
            .iter()
            .any(|error| error.contains("no initialized session"))
    );
}
