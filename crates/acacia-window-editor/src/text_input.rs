//! Whether a session's game takes text, and where it composes, which the
//! Game View asks of the editor's window for it.

use acacia_ecs::World;
use acacia_editor_play::PlayTextInput;
use acacia_window::WindowState;

/// What the game's window takes, with where it composes as fractions of the
/// window's size, or no text while it has no window state.
pub(super) fn requested(world: &World) -> PlayTextInput {
    let Some(state) = world.get_resource::<WindowState>() else {
        return PlayTextInput::default();
    };
    let (width, height) = (state.width as f32, state.height as f32);
    PlayTextInput {
        enabled: state.text_input_enabled,
        candidate_area: state
            .ime_candidate_area
            .filter(|_| width > 0.0 && height > 0.0)
            .map(|area| {
                [
                    area.x() / width,
                    area.y() / height,
                    area.width() / width,
                    area.height() / height,
                ]
            }),
    }
}
