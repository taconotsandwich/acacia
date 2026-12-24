/// A field with a box under it that takes focus from a press: a press moves
/// focus off a field only to what takes it, as in Slint.
pub const FIELD_AND_BOX_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
#away { position: absolute; left: 0; top: 40px; width: 240px; height: 40px; }
</style></head><body><input id="f" type="text"></input><div id="away" tabindex="-1"></div></body></html>"#;

/// Do what the window backend does with the commands a frame queued: record
/// them as the window's state and drop them, so the next frame asks only for
/// what changed.
pub fn apply_window_commands(world: &mut World) {
    let queued = {
        let mut commands = world.resource_mut::<WindowCommands>();
        std::mem::take(&mut commands.queue)
    };
    let mut state = world.resource_mut::<WindowState>();
    for command in queued {
        match command {
            WindowCommand::SetTextInputEnabled { enabled, .. } => {
                state.text_input_enabled = enabled;
            }
            WindowCommand::SetImeCandidateArea { area, .. } => state.ime_candidate_area = area,
            _ => {}
        }
    }
}
