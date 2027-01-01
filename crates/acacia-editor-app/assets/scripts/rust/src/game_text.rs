//! The text input the game in the Game View takes, claimed on the editor's
//! window for it. The Game View states the claim from the editor's script,
//! which cannot reach the window's claims itself; the window takes it late
//! in the frame, so the platform starts or stops its input method once the
//! frame is done, as for the editor's own text fields.

use acacia_app::App;
use acacia_core::WindowId;
use acacia_ecs::{Phase, Resource, World};
use acacia_window::{TextInputClaim, TextInputOwner, claim_text_input};

/// The window of the Game View that has the keyboard while the game takes
/// text, and where the game composes in it.
#[derive(Debug, Default)]
pub struct GameTextInput {
    wanted: Option<(WindowId, TextInputClaim)>,
    claimed: Option<(WindowId, TextInputClaim)>,
}

impl Resource for GameTextInput {}

impl GameTextInput {
    /// Ask for `wanted`, or for no text input for the game.
    pub fn set(&mut self, wanted: Option<(WindowId, TextInputClaim)>) {
        self.wanted = wanted;
    }
}

pub fn install(app: &mut App) {
    if app.world.get_resource::<GameTextInput>().is_some() {
        return;
    }
    app.add_resource(GameTextInput::default());
    app.add_exclusive_system(Phase::LateUpdate, claim);
}

/// Bring the windows' game claims in line with what the Game View asks for:
/// a window the game no longer composes in is released, and the one it
/// composes in claimed with where it composes.
fn claim(world: &mut World) {
    let Some((wanted, claimed)) = world
        .get_resource::<GameTextInput>()
        .map(|text| (text.wanted, text.claimed))
    else {
        return;
    };
    if wanted == claimed {
        return;
    }
    if let Some((window, _)) = claimed.filter(|(window, _)| wanted.map(|(to, _)| to) != Some(*window)) {
        claim_text_input(world, window, TextInputOwner::Game, None);
    }
    if let Some((window, claim)) = wanted {
        claim_text_input(world, window, TextInputOwner::Game, Some(claim));
    }
    world.resource_mut::<GameTextInput>().claimed = wanted;
}
