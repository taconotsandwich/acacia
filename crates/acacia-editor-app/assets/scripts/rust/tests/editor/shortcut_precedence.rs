use super::*;
use acacia_core::Entity;
use acacia_editor::state::{BuiltinTool, ToolId};
use acacia_editor_host::managed_editor::{
    CommandDeclaration, ExtensionProvider, LoadedEditorDeclarations, ManagedEditorDeclarations,
    ShortcutDeclaration, presentation::EditorDeclarationSnapshot,
};
use acacia_editor_ui::authoring::EditorAuthoring;

fn declare(app: &mut App, thread: &SessionThread, chord: &'static str) {
    let declarations = thread
        .handle()
        .with_services(move |services| {
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    ManagedEditorDeclarations {
                        commands: vec![CommandDeclaration {
                            id: "fixture.claim".into(),
                            display_name: "Claim".into(),
                            category: "Tests".into(),
                            description: String::new(),
                        }],
                        shortcuts: vec![ShortcutDeclaration {
                            command_id: "fixture.claim".into(),
                            shortcut: chord.into(),
                            context: None,
                        }],
                        ..Default::default()
                    },
                    ExtensionProvider::Rust,
                ))
                .unwrap();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(app);
}

#[test]
fn a_declared_letter_claims_its_key_without_blocking_another_tool_key() {
    let (mut app, thread, entity) = service_fixture();
    declare(&mut app, &thread, "W");
    let world = menus::point(&app, entity, "world-input", None);
    click_at(&mut app, world);
    let before = thread.handle().read().snapshot.active_tool.clone();
    viewport::keys(&mut app, &[("KeyW", true), ("KeyW", false)]);
    assert_eq!(thread.handle().read().snapshot.active_tool, before);
    assert!(
        notifications::toasts(&app, entity)
            .iter()
            .any(|toast| toast.0.contains("fixture.claim"))
    );
    viewport::keys(
        &mut app,
        &[
            ("KeyW", true),
            ("KeyW", false),
            ("KeyE", true),
            ("KeyE", false),
        ],
    );
    assert_eq!(
        thread.handle().read().snapshot.active_tool,
        ToolId::from(BuiltinTool::Rotate)
    );
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, world, &["RightButton"]);
    app.update();
    viewport::keys(&mut app, &[("KeyW", true)]);
    assert!(
        thread
            .handle()
            .with_services(|services| {
                services
                    .viewport_input()
                    .borrow()
                    .fly_dir()
                    .length_squared()
                    == 0.0
            })
            .unwrap()
    );
    viewport::keys(&mut app, &[("KeyW", false)]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn camera_with_selection(app: &mut App, thread: &SessionThread, entity: Entity) -> String {
    let node = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            session.snapshot().selected_node_id
        })
        .unwrap();
    run_until_idle(app);
    let world = menus::point(app, entity, "world-input", None);
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, world, &["RightButton"]);
    app.update();
    assert!(
        thread
            .handle()
            .with_services(|services| services.viewport_input().borrow().drag_mode().is_some())
            .unwrap()
    );
    node
}

#[test]
fn a_declared_escape_precedes_both_selection_scope_and_viewport_cancellation() {
    let (mut app, thread, entity) = service_fixture();
    declare(&mut app, &thread, "Escape");
    let node = camera_with_selection(&mut app, &thread, entity);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, node);
    assert!(
        thread
            .handle()
            .with_services(|services| services.viewport_input().borrow().drag_mode().is_some())
            .unwrap()
    );
    assert!(
        notifications::toasts(&app, entity)
            .iter()
            .any(|toast| toast.0.contains("fixture.claim"))
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn builtin_selection_escape_precedes_viewport_cancellation() {
    let (mut app, thread, entity) = service_fixture();
    camera_with_selection(&mut app, &thread, entity);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(thread.handle().read().snapshot.selected_node_ids.is_empty());
    assert!(
        thread
            .handle()
            .with_services(|services| services.viewport_input().borrow().drag_mode().is_some())
            .unwrap()
    );
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(
        thread
            .handle()
            .with_services(|services| services.viewport_input().borrow().drag_mode().is_none())
            .unwrap()
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
