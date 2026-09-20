use super::*;
use acacia_editor_ui::{platform::EditorPlatform, workflow::EditorWorkflow};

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
