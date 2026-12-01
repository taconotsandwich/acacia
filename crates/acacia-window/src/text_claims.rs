//! Who holds a window's text input.
//!
//! A window's input method is on while any owner claims it: the UI while one of
//! its fields in that window has focus, the game while a script holds a text
//! session. Each owner states only its own claim, so a UI field losing focus
//! no longer turns off text input a game session still holds.

use std::collections::BTreeMap;

use acacia_core::Rect;
use acacia_ecs::{Resource, World};

use crate::{WindowCommands, WindowId, WindowState, Windows};

/// Who claims a window's text input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputOwner {
    /// The UI, while a text field in the window has focus.
    Ui,
    /// The game, while a script holds a text input session.
    Game,
}

/// Semantic purpose of an active text input field.
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextInputPurpose {
    #[default]
    Text = 0,
    Number = 1,
    Decimal = 2,
    Email = 3,
    Url = 4,
    Password = 5,
    Search = 6,
    Phone = 7,
}

/// One owner's claim on a window's text input.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct TextInputClaim {
    /// Where the owner composes, in the window's physical pixels. `None` lets
    /// the platform place its candidates.
    pub candidate_area: Option<Rect>,
    /// Semantic purpose of the field being entered.
    pub purpose: TextInputPurpose,
}

/// Every owner's claim, per window.
#[derive(Debug, Default)]
pub struct TextInputClaims {
    windows: BTreeMap<WindowId, OwnerClaims>,
}

impl Resource for TextInputClaims {}

#[derive(Debug, Default, Clone, Copy)]
struct OwnerClaims {
    ui: Option<TextInputClaim>,
    game: Option<TextInputClaim>,
}

impl TextInputClaims {
    /// The claim `owner` holds on `window`.
    pub fn get(&self, window: WindowId, owner: TextInputOwner) -> Option<TextInputClaim> {
        let claims = self.windows.get(&window)?;
        match owner {
            TextInputOwner::Ui => claims.ui,
            TextInputOwner::Game => claims.game,
        }
    }

    /// Whether `window` takes text, and where it composes. A focused UI
    /// field's caret comes first, as that is where the person is typing; the
    /// game's area stands only while no field has focus.
    pub fn resolve(&self, window: WindowId) -> (bool, Option<Rect>) {
        let (enabled, area, _) = self.resolve_claim(window);
        (enabled, area)
    }

    /// Resolve whether `window` takes text, where it composes, and for what purpose.
    pub fn resolve_claim(&self, window: WindowId) -> (bool, Option<Rect>, TextInputPurpose) {
        let Some(claims) = self.windows.get(&window) else {
            return (false, None, TextInputPurpose::Text);
        };
        let (area, purpose) = match claims.ui {
            Some(ui) => (ui.candidate_area, ui.purpose),
            None => match claims.game {
                Some(game) => (game.candidate_area, game.purpose),
                None => (None, TextInputPurpose::Text),
            },
        };
        (claims.ui.is_some() || claims.game.is_some(), area, purpose)
    }

    fn set(&mut self, window: WindowId, owner: TextInputOwner, claim: Option<TextInputClaim>) {
        let claims = self.windows.entry(window).or_default();
        match owner {
            TextInputOwner::Ui => claims.ui = claim,
            TextInputOwner::Game => claims.game = claim,
        }
        if claims.ui.is_none() && claims.game.is_none() {
            self.windows.remove(&window);
        }
    }
}

/// State `owner`'s claim on `window`'s text input, or release it with `None`,
/// and tell the window what every claim adds up to.
///
/// The window's state takes the answer at once, in the frame the claim changed
/// in, so whatever runs after that in the frame reads it. The platform carries
/// the commands out only once the frame is done, which is when its input
/// method starts or stops capturing. Only what changes is queued, so a window
/// already in the state asked for is not told again every frame.
pub fn claim_text_input(world: &mut World, window: WindowId, owner: TextInputOwner, claim: Option<TextInputClaim>) {
    if world.get_resource::<TextInputClaims>().is_none() {
        world.insert_resource(TextInputClaims::default());
    }
    let (enabled, area, purpose) = {
        let claims = world.resource_mut::<TextInputClaims>();
        claims.set(window, owner, claim);
        claims.resolve_claim(window)
    };

    let current = world
        .get_resource::<Windows>()
        .and_then(|windows| windows.get(window).map(text_state));
    let current = current.or_else(|| {
        world
            .get_resource::<WindowState>()
            .filter(|state| state.id == window)
            .map(|state| text_state(&state))
    });
    let (current_enabled, current_area, current_purpose) = current.unwrap_or((false, None, TextInputPurpose::Text));
    if current_enabled == enabled && current_area == area && current_purpose == purpose {
        return;
    }
    let record = |state: &mut WindowState| {
        state.text_input_enabled = enabled;
        state.ime_candidate_area = area;
        state.text_input_purpose = purpose;
    };
    if let Some(state) = world
        .get_resource_mut::<Windows>()
        .and_then(|windows| windows.get_mut(window))
    {
        record(state);
    }
    if let Some(state) = world
        .get_resource_mut::<WindowState>()
        .filter(|state| state.id == window)
    {
        record(state);
    }
    if let Some(commands) = world.get_resource_mut::<WindowCommands>() {
        if current_enabled != enabled {
            commands.set_text_input_enabled_for(window, enabled);
        }
        if current_purpose != purpose {
            commands.set_text_input_purpose_for(window, purpose);
        }
        // An owner that is gone hands back no area: the platform forgets
        // where it was composing rather than keeping a stale caret.
        if current_area != area {
            commands.set_ime_candidate_area_for(window, area);
        }
    }
}

fn text_state(state: &WindowState) -> (bool, Option<Rect>, TextInputPurpose) {
    (
        state.text_input_enabled,
        state.ime_candidate_area,
        state.text_input_purpose,
    )
}

#[cfg(test)]
#[path = "tests/text_claims/mod.rs"]
mod tests;
