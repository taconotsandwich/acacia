use super::*;
use acacia_editor_ui::{platform::EditorPlatform, workflow::EditorWorkflow};

/// Slint's rebuild prompt asks "Rebuild before entering Play?" under its
/// reason, stays open on Escape and on a click on its panel, and cancels on
/// a click on its scrim (`script_rebuild_dialog.slint` 12-60).
#[test]
fn the_rebuild_prompt_cancels_on_its_scrim_only() {
    let (mut app, thread, entity) = service_fixture();
    app.world.resource_mut::<EditorWorkflow>().rebuild = Some((
        "Rebuild Scripts".into(),
        "The project's script sources have not been built yet.".into(),
    ));
    settle(&mut app);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let question = document.element_handle("rebuild-question").unwrap();
        assert_eq!(
            acacia_ui::presentation_text(document, question).unwrap(),
            "Rebuild before entering Play?"
        );
    }
    let open = |app: &App| app.world.resource::<EditorWorkflow>().rebuild.is_some();
    let panel = asset_browser::rect(&app, entity, "rebuild-dialog", None);
    assert_eq!(panel.width.get(), 440.0);
    click_at(&mut app, [panel.x + 8.0, panel.y + 8.0]);
    assert!(open(&app), "a click on the panel keeps it");
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(open(&app), "Escape keeps it");
    let scrim = asset_browser::rect(&app, entity, "rebuild-backdrop", None);
    click_at(&mut app, [scrim.x + 8.0, scrim.y + 8.0]);
    assert!(!open(&app), "a click on the scrim cancels");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn an_open_modal_rejects_a_queued_inspector_commit() {
    for kind in ["rebuild", "native", "project"] {
        let (mut app, thread, entity) = fixture();
        thread
            .handle()
            .command(|session| session.new_world(None))
            .unwrap();
        thread
            .handle()
            .command(|session| session.create_node())
            .unwrap();
        settle(&mut app);
        let source = position_source(&app, &thread, entity);
        type_field(&mut app, entity, &source, "91");
        let before = thread.handle().read().snapshot.nodes.clone();
        match kind {
            "rebuild" => {
                app.world.resource_mut::<EditorWorkflow>().rebuild =
                    Some(("Rebuild".into(), "Scripts changed".into()));
            }
            "native" => app.world.resource_mut::<EditorPlatform>().dialog_open = true,
            _ => {
                let platform = app.world.resource_mut::<EditorPlatform>();
                platform.new_project.begin(None, std::env::temp_dir());
                platform.project_window = Some(0);
            }
        }
        submit_field(&mut app, entity, source);
        assert_eq!(thread.handle().read().snapshot.nodes, before, "{kind}");
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }
}
