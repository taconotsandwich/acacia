use super::*;
use acacia_editor_host::managed_editor::{
    presentation::EditorDeclarationSnapshot, CommandDeclaration, EditorWindowDeclaration,
    ExtensionProvider, LoadedEditorDeclarations, ManagedEditorDeclarations, ShortcutDeclaration,
};
use acacia_editor_ui::{authoring::EditorAuthoring, dock::EditorDock};

const WINDOW: &str = "fixture.window";

/// A command whose F9 works only in the fixture window. Its Rust provider
/// has no handler, so running it posts a toast saying so.
fn install(app: &mut App, thread: &SessionThread) {
    let declarations = thread
        .handle()
        .with_services(|services| {
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    ManagedEditorDeclarations {
                        windows: vec![EditorWindowDeclaration {
                            id: WINDOW.into(),
                            title: "Fixture".into(),
                            category: "Test".into(),
                            default_dock_area: "Right".into(),
                        }],
                        commands: vec![CommandDeclaration {
                            id: "fixture.next".into(),
                            display_name: "Next".into(),
                            category: "Shortcuts".into(),
                            description: String::new(),
                        }],
                        shortcuts: vec![ShortcutDeclaration {
                            command_id: "fixture.next".into(),
                            shortcut: "F9".into(),
                            context: Some(WINDOW.into()),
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

/// The middle of the pane showing `panel` in the main window.
fn pane(app: &App, panel: &str) -> [f32; 2] {
    let dock = app.world.resource::<EditorDock>();
    let origin = dock.bounds[&0];
    let leaf = dock.frames[&0]
        .leaves
        .iter()
        .find(|leaf| leaf.selected_panel == panel)
        .unwrap();
    [
        origin[0] + leaf.x + leaf.w / 2.0,
        origin[1] + leaf.y + leaf.h / 2.0,
    ]
}

fn f9(app: &mut App) {
    viewport::keys(app, &[("F9", true), ("F9", false)]);
}

#[test]
fn declared_shortcut_runs_its_command_only_in_its_window() {
    let (mut app, thread, entity) = service_fixture();
    install(&mut app, &thread);
    // The Inspector's pane shows the fixture window in its place.
    for leaf in &mut app
        .world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
    {
        if leaf.selected_panel == "inspector" {
            leaf.selected_panel = WINDOW.into();
        }
    }
    run_until_idle(&mut app);

    f9(&mut app);
    assert!(
        notifications::toasts(&app, entity).is_empty(),
        "no window has focus yet"
    );

    let hierarchy = pane(&app, "world-hierarchy");
    click_at(&mut app, hierarchy);
    f9(&mut app);
    assert!(
        notifications::toasts(&app, entity).is_empty(),
        "the Hierarchy has focus"
    );

    let window = pane(&app, WINDOW);
    click_at(&mut app, window);
    f9(&mut app);
    let toasts = notifications::toasts(&app, entity);
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert!(
        toasts[0].0.contains("no executable Rust command handler"),
        "{toasts:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
