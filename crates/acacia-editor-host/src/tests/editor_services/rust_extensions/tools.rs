use super::*;
use crate::{
    input_focus::InputContext,
    managed_editor::ToolModifiers,
    viewport_contract::ToolShape,
    viewport_input::{WorldPointer, WorldPointerPhase},
};
use acacia_editor::{
    dock::controller::DockWindow,
    state::{BuiltinTool, NodeDimension, ToolId},
};
use acacia_editor_protocol::viewport::ToolPointerButton;
use std::io::Write;

fn source(fixture: &Fixture, revision: &str) {
    fixture.write_source(revision);
    write!(
        std::fs::OpenOptions::new()
            .append(true)
            .open(&fixture.source)
            .unwrap(),
        "{}",
        include_str!("../rust_tool_fixture.rs")
    )
    .unwrap();
}

fn pointer(services: &std::rc::Rc<EditorServices>, phase: WorldPointerPhase) {
    assert!(
        services
            .world_pointer(WorldPointer {
                phase,
                button: "left",
                modifiers: ToolModifiers::default(),
                position: [2.0, 3.0],
                buffer_position: [2.0, 3.0],
            })
            .is_none()
    );
}

fn activate(services: &std::rc::Rc<EditorServices>, id: &str) {
    assert!(
        services
            .session()
            .borrow_mut()
            .activate_tool(id)
            .is_success()
    );
    assert!(services.sync_active_tool());
}

#[test]
fn rust_tools_run_in_the_viewport_and_retire_before_reload() {
    let fixture = Fixture::new();
    source(&fixture, "first");
    fixture.build();
    let services = fixture.services();
    services
        .session()
        .borrow_mut()
        .set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
    fixture.install(&services);
    assert!(
        fixture
            .calls()
            .iter()
            .any(|call| call == "first:tool:enabled")
    );
    services
        .execute_extension_command("menu:Fixture/Activate Paint")
        .unwrap();
    assert!(services.sync_active_tool());
    let nodes = services.session().borrow().snapshot().nodes.len();
    pointer(&services, WorldPointerPhase::Down);
    assert_eq!(
        services.session().borrow().snapshot().nodes.len(),
        nodes + 1
    );
    assert_eq!(
        services.active_extension_tool().1,
        Some(ToolPointerButton::Primary)
    );
    pointer(&services, WorldPointerPhase::Move);
    pointer(&services, WorldPointerPhase::Up);
    assert!(services.active_extension_tool().1.is_none());
    assert!(services.extension_tool_key("KeyP", true, ToolModifiers::default()));
    assert!(!services.extension_tool_key("UnknownKey", true, ToolModifiers::default()));
    services.draw_extension_tool();
    assert_eq!(
        services.extension_tool_shapes(),
        vec![ToolShape::Line {
            from: [1.0, 0.0, 0.0],
            to: [2.0, 3.0, 4.0],
            color: [0.25, 0.5, 1.0, 1.0],
            overlay: true,
        }]
    );
    assert!(fixture.calls().iter().any(|call| call == "first:tool:drag"));
    activate(&services, "fixture.unavailable");
    assert_eq!(
        services.session().borrow().active_tool(),
        &ToolId::from(BuiltinTool::Select)
    );
    assert!(
        services.extension_tool_shapes().is_empty(),
        "An unavailable replacement kept the previous drawing"
    );
    activate(&services, "fixture.paint");
    services.escape_world_view();
    assert!(services.sync_active_tool());
    assert_eq!(
        services.session().borrow().active_tool(),
        &ToolId::from(BuiltinTool::Select)
    );
    let claim = services.claim_input(DockWindow::Main, InputContext::Viewport);
    activate(&services, "fixture.paint");
    pointer(&services, WorldPointerPhase::Down);
    assert_eq!(
        services.active_extension_tool().1,
        Some(ToolPointerButton::Primary)
    );
    services.release_input(&DockWindow::Main, &claim);
    assert!(services.sync_active_tool());
    assert!(services.active_extension_tool().1.is_none());
    assert_eq!(
        services.session().borrow().active_tool(),
        &ToolId::from(BuiltinTool::Select)
    );
    activate(&services, "fixture.paint");
    assert!(services.extension_tool_key("KeyX", true, ToolModifiers::default()));
    assert_eq!(
        services.session().borrow().active_tool(),
        &ToolId::from(BuiltinTool::Select)
    );
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Rust tool key failure"))
    );
    assert!(services.sync_active_tool());

    let (result, plain) =
        services
            .session()
            .borrow_mut()
            .create_node_with_preset("Plain", &[], NodeDimension::D3);
    assert!(result.is_success());
    let plain = plain.unwrap();
    assert!(
        !services
            .session()
            .borrow_mut()
            .activate_tool("fixture.camera")
            .is_success()
    );
    let (result, camera) = services.session().borrow_mut().create_node_with_preset(
        "Camera",
        &["Camera3D"],
        NodeDimension::D3,
    );
    assert!(result.is_success(), "{}", result.message);
    assert!(
        services
            .session()
            .borrow_mut()
            .select_node(&camera.unwrap())
            .is_success()
    );
    activate(&services, "fixture.camera");
    assert!(
        services
            .session()
            .borrow_mut()
            .select_node(&plain)
            .is_success()
    );
    assert!(services.sync_active_tool());
    assert_eq!(
        services.session().borrow().active_tool(),
        &ToolId::from(BuiltinTool::Select)
    );
    assert!(
        fixture
            .calls()
            .iter()
            .any(|call| call == "first:camera:deactivated")
    );

    activate(&services, "fixture.paint");
    source(&fixture, "second");
    fixture.build();
    fixture.install(&services);
    assert_eq!(
        services.session().borrow().active_tool().as_str(),
        "fixture.paint"
    );
    assert!(services.sync_active_tool());
    services.draw_extension_tool();
    assert!(matches!(
        services.extension_tool_shapes()[..],
        [ToolShape::Line {
            from: [0.0, 0.0, 0.0],
            ..
        }]
    ));
    let calls = fixture.calls();
    let disable = calls
        .iter()
        .position(|call| call == "first:tool:disabled")
        .unwrap();
    let unload = calls
        .iter()
        .position(|call| call == "first:unloading")
        .unwrap();
    assert!(disable < unload);
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.as_str() == "first:tool:enabled")
            .count(),
        1
    );
    services.shutdown_with_host();
    assert_eq!(
        fixture
            .calls()
            .iter()
            .filter(|call| call.as_str() == "second:tool:disabled")
            .count(),
        1
    );
}
