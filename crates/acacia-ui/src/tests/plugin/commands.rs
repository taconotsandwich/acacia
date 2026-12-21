use super::*;
use acacia_ui_api::UICollectionId;
use acacia_ui_mount::UIActionQueueExt;
use acacia_ui_mount::{UICollectionRecord, UISelectionKey};

#[test]
fn nested_pointer_commands_identify_the_nearest_authored_owner() {
    let (mut app, canvas) = action_probe_app();
    app.world.add_component(
        canvas,
        overlay_canvas(loaded_ui_document(
            r#"
<html><head><style>
html, body { margin: 0; padding: 0; }
#outer { width: 160px; height: 100px; }
#owner { width: 100px; height: 60px; padding: 0; border-width: 0; }
#label { display: block; width: 60px; height: 30px; }
</style></head><body><div id="outer" command="--outer">
<button id="owner" command="--open"><span id="label">File</span></button>
</div></body></html>"#,
        )),
    );
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &["LeftButton"]);
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &[]);
    app.run_frame(FrameExecution::UpdateOnly);

    let store = app.world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let owner = state.element_handle(&app.world, "owner").unwrap();
    let label = state.element_handle(&app.world, "label").unwrap();
    let stream = app.world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.ui_actions();
    let click = actions
        .iter()
        .find(|record| record.event.what() == (UIEventId::Click, UIEventPhase::End))
        .unwrap();
    assert_eq!(
        click.event.source,
        acacia_events::entity_to_u64(label),
        "pointer actions retain the actual hit element"
    );
    let commands = actions
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
        .collect::<Vec<_>>();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].event.source, acacia_events::entity_to_u64(owner));
    assert_eq!(
        commands[0].event.payload.data().unwrap(),
        UIActionPayloadData::Command(UIActionCommand {
            action: UIActionId::from_name("--open"),
            argument: UIOptionValue::none(),
        })
    );
}

#[test]
fn projected_item_commands_match_the_collection_item_handle() {
    let (mut app, canvas) = action_probe_app();
    app.world.add_component(
        canvas,
        overlay_canvas(loaded_ui_document(
            r#"
<html><head><style>
html, body { margin: 0; padding: 0; }
#rows { display: flex; flex-direction: column; width: 160px; }
button { width: 160px; height: 40px; padding: 0; border-width: 0; }
span { display: block; width: 100px; height: 40px; }
</style><template name="file">
<button id="item" command="--open" acacia-item-key="$key"><span id="label" acacia-bind-text="$key"></span></button>
</template></head><body><div id="rows" acacia-items="files" acacia-item-template="file"></div></body></html>"#,
        )),
    );
    app.run_frame(FrameExecution::UpdateOnly);
    let key = UISelectionKey::Text("notes.txt".into());
    UIDocumentStore::with_instance_mut(&mut app.world, canvas, |world, state| {
        acacia_ui_mount::replace_presentation_collection(
            world,
            state,
            UICollectionId::from_name("files"),
            vec![UICollectionRecord::new(key.clone(), vec![])],
        )
        .unwrap();
    })
    .unwrap();
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &["LeftButton"]);
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &[]);
    app.run_frame(FrameExecution::UpdateOnly);

    let store = app.world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let rows = state.element_handle(&app.world, "rows").unwrap();
    let item = state.collection_item_handle(&app.world, rows, &key, "item").unwrap();
    let label = state.collection_item_handle(&app.world, rows, &key, "label").unwrap();
    let stream = app.world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.ui_actions();
    let click = actions
        .iter()
        .find(|record| record.event.what() == (UIEventId::Click, UIEventPhase::End))
        .unwrap();
    assert_eq!(click.event.source, acacia_events::entity_to_u64(label));
    let actions2 = stream.ui_actions();
    let command = actions2
        .iter()
        .find(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
        .unwrap();
    assert_eq!(
        command.event.source,
        acacia_events::entity_to_u64(item),
        "gameplay can identify the invoked collection row"
    );
}
