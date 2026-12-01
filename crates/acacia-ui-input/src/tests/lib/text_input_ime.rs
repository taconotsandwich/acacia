// Composing with an input method. A preedit is text the platform still holds:
// it is displayed in place of what it will replace, it is never in the value a
// consumer reads, and it is nothing the history can step through. Only the
// commit is an edit, and it is one edit however many characters it carries.

use acacia_core::Rect;
use acacia_window::{TextInputClaim, TextInputOwner, WindowCommand, WindowCommands};

/// The press that focuses a field turns its window's text input on in that
/// same frame, so whatever runs after input reads a window taking text; the
/// press that takes focus away turns it off as soon. The platform is told
/// once, by the command the frame queued.
#[test]
fn press_on_field_enables_text_input_before_update() {
    let (mut world, _entity) = input_canvas(FIELD_AND_BOX_DOC, 300, 100);
    drive_window_pointer(&mut world, IN_FIELD, &["LeftButton"]);
    step_ui_input(&mut world);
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
    step_ui_input(&mut world);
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
    let chat = Rect {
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
            purpose: Default::default(),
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
