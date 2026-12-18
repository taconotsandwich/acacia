pub fn a_chord_stands_for_the_command_the_element_named() {
    let (mut world, canvas) = navigation_world(COMMAND_PAGE);
    let save = node_index(&world, canvas, "#save");

    hold_keys(&mut world, &["ControlLeft"]);
    assert_eq!(
        commands(&world),
        Vec::new(),
        "a modifier on its own is not a chord"
    );

    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        vec![(canvas, save, acacia_ui_api::UIActionId::from_name("--save"))],
        "the chord should publish the command its element names"
    );
}
// Keys that stand for a command. An element writes the chord beside the
// `command="--..."` it already names, and pressing the chord publishes the same
// command a press on the element publishes -- decided by what the modal scope
// that is up allows, by whether the element focus is on wanted the keys, and
// by how near focus the chord was written.

/// Three chords on a row of boxes: one accelerated, one bare, and one naming a
/// modifier this build has no key for, which is therefore no chord at all.
pub(crate) const COMMAND_PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#save { width: 60px; height: 40px; }
#quit { width: 60px; height: 40px; }
#odd { width: 60px; height: 40px; }
</style></head><body><div id="save" command="--save" aria-keyshortcuts="Control+S"></div><div id="quit" command="--quit" aria-keyshortcuts="Escape"></div><div id="odd" command="--odd" aria-keyshortcuts="Meta+S"></div></body></html>"#;

/// Every command this frame published: which canvas and element it names, and
/// which authored action it stands for.
pub(crate) fn commands(world: &World) -> Vec<(acacia_core::Entity, u32, acacia_ui_api::UIActionId)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
        .map(|record| {
            let acacia_ui_api::UIActionPayloadData::Command(command) = record
                .event
                .payload
                .data()
                .expect("a published command should decode")
            else {
                panic!("a command must carry a command payload");
            };
            (record.canvas, record.node, command.action)
        })
        .collect()
}
