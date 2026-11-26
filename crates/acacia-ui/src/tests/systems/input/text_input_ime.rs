// Composing with an input method. A preedit is text the platform still holds:
// it is displayed in place of what it will replace, it is never in the value a
// consumer reads, and it is nothing the history can step through. Only the
// commit is an edit, and it is one edit however many characters it carries.

use acacia_window::{
    TextInputClaim, TextInputOwner, WindowCandidateArea, WindowCommand, WindowCommands,
};

/// A field with a box under it that takes focus from a press: a press moves
/// focus off a field only to what takes it, as in Slint.
pub(in crate::systems) const FIELD_AND_BOX_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
#away { position: absolute; left: 0; top: 40px; width: 240px; height: 40px; }
</style></head><body><input id="f" type="text"></input><div id="away" tab-index="-1"></div></body></html>"#;

/// Do what the window backend does with the commands a frame queued: record
/// them as the window's state and drop them, so the next frame asks only for
/// what changed.
pub(in crate::systems) fn apply_window_commands(world: &mut World) {
    let queued = {
        let commands = world.resource_mut::<WindowCommands>();
        std::mem::take(&mut commands.queue)
    };
    let state = world.resource_mut::<WindowState>();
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

/// The press that focuses a field turns its window's text input on in that
/// same frame, so whatever runs after input reads a window taking text; the
/// press that takes focus away turns it off as soon. The platform is told
/// once, by the command the frame queued.
#[test]
fn press_on_field_enables_text_input_before_update() {
    let (mut world, _entity) = input_canvas(FIELD_AND_BOX_DOC, 300, 100);
    drive_window_pointer(&mut world, IN_FIELD, &["LeftButton"]);
    ui_input_system(&mut world);
    assert!(
        world.resource::<WindowState>().text_input_enabled,
        "the frame the field takes focus in reads the window taking text"
    );
    let told: Vec<bool> = world
        .resource::<WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            WindowCommand::SetTextInputEnabled { enabled, .. } => Some(*enabled),
            _ => None,
        })
        .collect();
    assert_eq!(told, [true], "the platform is told once");

    pointer_frame(&mut world, IN_FIELD, &[]);
    drive_window_pointer(&mut world, [20.0, 60.0], &["LeftButton"]);
    ui_input_system(&mut world);
    assert!(
        !world.resource::<WindowState>().text_input_enabled,
        "the frame focus leaves the field in reads the window taking no text"
    );
}

/// A game's text session holds the window's text input on its own: a field
/// that takes focus and loses it again hands the input method back to the
/// game, composing where the game asked, instead of turning it off.
#[test]
fn game_session_survives_a_ui_field_losing_focus() {
    let (mut world, _entity) = input_canvas(FIELD_AND_BOX_DOC, 300, 100);
    let window = world.resource::<WindowState>().id;
    let chat = WindowCandidateArea {
        x: 8.0,
        y: 70.0,
        width: 2.0,
        height: 20.0,
    };
    acacia_window::claim_text_input(
        &mut world,
        window,
        TextInputOwner::Game,
        Some(TextInputClaim {
            candidate_area: Some(chat),
        }),
    );
    apply_window_commands(&mut world);

    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    apply_window_commands(&mut world);
    assert!(world.resource::<WindowState>().text_input_enabled);

    pointer_frame(&mut world, [20.0, 60.0], &["LeftButton"]);
    let turned_off = world.resource::<WindowCommands>().queue.iter().any(|command| {
        matches!(
            command,
            WindowCommand::SetTextInputEnabled { enabled: false, .. }
        )
    });
    assert!(!turned_off, "the field losing focus does not end the game's text input");
    apply_window_commands(&mut world);
    let state = world.resource::<WindowState>();
    assert!(state.text_input_enabled, "the game's session still holds text input");
    assert_eq!(
        state.ime_candidate_area,
        Some(chat),
        "and the platform composes where the game asked again"
    );
}
