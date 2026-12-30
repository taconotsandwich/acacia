use super::*;
use crate::render_coordinator::gizmos::ExtensionGizmos;
use acacia_editor::state::{EditorState, Node};

#[test]
fn package_editor_drawers_paint_authored_targets_without_loading_game_code() {
    crate::initialize_editor_registry();
    let fixture = Fixture::new(&[]);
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
    state.set_project("rust-editor", fixture.project.path().display().to_string(), "ready");
    state.new_world("assets/worlds/main.acacia");
    state.set_nodes(vec![first, other]);
    state.select_node(selected);
    let services =
        crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::from_state(state));
    fixture.install(&services);
    let declarations = services.managed_editor.borrow();
    let mut gizmos = ExtensionGizmos::new(
        &declarations.gizmos,
        services.extension_invocations.borrow().gizmos(),
        Box::new(crate::managed_editor::EditorGizmoDrawing::new(
            services
                .rust_editor(crate::managed_editor::ExtensionProvider::Linked)
                .into_iter()
                .collect(),
        )),
    )
    .unwrap();
    drop(declarations);
    let snapshot = services.session().borrow().snapshot();
    let frame = gizmos.draw(&snapshot);
    assert_eq!(frame.shapes.len(), 4);
    assert_eq!(
        frame.shapes[0],
        acacia_editor_protocol::viewport::GizmoShape::Line {
            from: [10.0, 2.0, 0.0],
            to: [14.0, 2.0, 0.0],
            color: [1.0, 0.0, 0.0, 1.0],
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
    assert!(stopped.shapes.is_empty());
    assert!(
        stopped
            .errors
            .iter()
            .any(|error| error.contains("No linked Rust editor session is running")),
        "{:?}",
        stopped.errors
    );
}

#[test]
fn a_gizmo_failure_is_reported_again_after_extension_reload() {
    use crate::game_view_metrics::RenderBufferMetrics;
    use crate::render_coordinator::tick::EditorSurfaceMetrics;
    use crate::viewport_input::ViewportInput;
    use std::time::Instant;

    crate::initialize_editor_registry();
    let fixture = Fixture::new(&[]);
    let selected = "6f1c3a52-6d0e-4f43-9d1a-0b6a3b1e7a02";
    let mut turret = Node::new(selected, "Turret");
    turret.position = [10.0, 2.0, 0.0];
    turret.scripts.insert(
        "game::Turret".into(),
        acacia_binary::Value::Table(
            [("range".into(), acacia_binary::Value::Float(4.0))]
                .into_iter()
                .collect(),
        ),
    );
    let mut state = EditorState::default();
    state.set_project("rust-editor", fixture.project.path().display().to_string(), "ready");
    state.new_world("assets/worlds/main.acacia");
    state.set_nodes(vec![turret]);
    state.select_node(selected);
    let services =
        crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::from_state(state));

    let render_once = || {
        services.render().request_viewport(1);
        let published = services.session().borrow_mut().publish_snapshot();
        let update = services.render().tick_visible(
            &mut services.session().borrow_mut(),
            &published,
            &services.dock().borrow(),
            &ViewportInput::default(),
            EditorSurfaceMetrics {
                world: Some(RenderBufferMetrics::new(64, 64, 1.0)),
                asset_preview: None,
                game_view: None,
            },
            Instant::now(),
        );
        assert!(
            update.surfaces.viewport_view_mode.is_some(),
            "the Viewport must render a frame"
        );
        update.surfaces.gizmo_errors
    };

    fixture.install(&services);
    let first = render_once();
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("broken fixture gizmo"), "{first:?}");
    assert!(
        render_once().is_empty(),
        "the same failure must not repeat within one code load"
    );

    // Reloading replaces ExtensionGizmos, clearing its seen-errors set.
    fixture.revise("second");
    fixture.install(&services);
    let reloaded = render_once();
    assert_eq!(reloaded.len(), 1, "{reloaded:?}");
    assert!(reloaded[0].contains("broken fixture gizmo"), "{reloaded:?}");
    assert!(
        render_once().is_empty(),
        "after reload the failure must again be reported once"
    );
    assert!(
        fixture.calls().iter().any(|call| call == "second:gizmo.aim"),
        "reloaded gizmo drawer must run under the new revision: {:?}",
        fixture.calls()
    );
    services.shutdown_with_host();
}
