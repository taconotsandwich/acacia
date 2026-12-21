// Helpers for testing that `aria-keyshortcuts` is a label only and carries no
// command execution of its own.

pub const COMMAND_PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#save { width: 60px; height: 40px; }
#quit { width: 60px; height: 40px; }
#odd { width: 60px; height: 40px; }
</style></head><body><div id="save" command="--save" aria-keyshortcuts="Control+S"></div><div id="quit" command="--quit" aria-keyshortcuts="Escape"></div><div id="odd" command="--odd" aria-keyshortcuts="Meta+S"></div></body></html>"#;

pub fn aria_keyshortcuts_is_a_label_only() {
    let (mut world, canvas) = navigation_world(COMMAND_PAGE);
    let save = node_index(&world, canvas, "#save");
    assert_eq!(
        self::canvas(&world, canvas)
            .value_at(&world, save, "aria-keyshortcuts")
            .as_deref(),
        Some("Control+S"),
        "aria-keyshortcuts remains readable as a label"
    );

    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        Vec::new(),
        "aria-keyshortcuts must not execute commands when pressed"
    );
}

/// Every command this frame published: which canvas and element it names, and
/// which authored action it stands for.
pub(crate) fn commands(world: &World) -> Vec<(acacia_core::Entity, Entity, acacia_ui_api::UIActionId)> {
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
