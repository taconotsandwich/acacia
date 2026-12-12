//! The input the editor sends a live play session, and what the session
//! reports of its input state back.

use serde::{Deserialize, Serialize};

/// One input event for a live play session.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum PlayInput {
    /// Exactly these keys are held: bare control names (e.g. `"Space"`,
    /// `"ArrowLeft"`, `"A"`) matching the engine's `Key` enum. Empty releases
    /// all keys.
    Keys(Vec<String>),
    /// The complete keyboard layout label table, by physical key name.
    /// Replaces earlier labels; omitted keys use the built-in US labels.
    KeyLabels(Vec<(String, String)>),
    /// Text inserted into the keyboard, read through a script's
    /// `TextInputSession.CommittedThisFrame` rather than as physical key names,
    /// so text-entry UI and held-key controls stay independent.
    Text(String),
    /// The cursor at `(x, y)` with exactly `buttons` held: bare names under
    /// `Mouse/` (e.g. `"LeftButton"`). Empty releases all buttons.
    Pointer { x: f32, y: f32, buttons: Vec<String> },
    /// The wheel moved by `(x, y)` this frame, the deltas the platform
    /// reported, which a built game reads as `Mouse/ScrollDelta`.
    Scroll { x: f32, y: f32 },
    /// The mouse moved by `(x, y)` this frame while the game held the cursor:
    /// the raw motion the platform reported, which a built game reads as
    /// `Mouse/Delta` while a locked cursor stays put.
    MouseMotion { x: f32, y: f32 },
    /// The input method composed in the Game View while the game takes text,
    /// as a built game's window reports its composition. The game reads it
    /// through `TextInputSession.Composition`.
    Composition(PlayComposition),
    /// One control changed on the gamepad numbered `pad`: `control` is the
    /// bare name under `Gamepad/` (e.g. `"South"`, `"LeftStickX"`). The
    /// editor reads the pads and numbers them, since the session has no
    /// devices of its own.
    Gamepad {
        pad: u32,
        control: String,
        value: PlayGamepadValue,
    },
    /// The editor freed the game's cursor, as Shift+Escape in the Game View
    /// does. The game's window holds a free cursor that shows from then on,
    /// and the game reads it so until it asks for another, as a built game
    /// reads a cursor the platform freed.
    FreeCursor,
    /// A press and the text it produced, delivered together.
    KeyText { key: String, text: String },
}

/// One step of a composition, as the platform reported it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum PlayComposition {
    /// The input method opened a composition.
    Started,
    /// The uncommitted preedit changed. `selection` is a byte range inside
    /// `text`.
    Updated {
        text: String,
        selection: Option<(usize, usize)>,
    },
    /// The composition ended without committing what it still held.
    Ended,
}

/// What a gamepad control did.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum PlayGamepadValue {
    /// A button went down (`true`) or up.
    Button(bool),
    /// An axis moved to this value.
    Axis(f32),
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct PlayInputState {
    pub keyboard_down: Vec<String>,
    pub keyboard_held: Vec<String>,
    pub keyboard_up: Vec<String>,
    pub keyboard_text: String,
    pub mouse_down: Vec<String>,
    pub mouse_held: Vec<String>,
    pub mouse_up: Vec<String>,
    pub mouse_position: [f32; 2],
    pub mouse_delta: [f32; 2],
    pub pending_events: usize,
    pub schemes: Vec<PlayInputScheme>,
    pub devices: Vec<PlayInputDevice>,
    pub users: Vec<PlayInputUser>,
    pub actions: Vec<PlayInputAction>,
    pub trace: Vec<PlayInputTraceEntry>,
}

/// One retained transition; held Actuated callbacks are not intent-log entries.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct PlayInputTraceEntry {
    pub user: u32,
    pub sequence: u64,
    pub map: String,
    pub action: String,
    pub phase: String,
    pub value: String,
    pub device: Option<u32>,
    pub timestamp: f64,
    pub frame: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayInputScheme {
    pub name: String,
    pub requires: Vec<String>,
    pub default: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayInputDevice {
    pub id: u32,
    pub kind: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayInputUser {
    pub index: u32,
    pub scheme: Option<String>,
    pub devices: Vec<u32>,
    pub contexts: Vec<PlayInputContext>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayInputContext {
    pub name: String,
    pub map: String,
    pub priority: i32,
    pub blocking: String,
    pub blocked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayInputAction {
    pub user: u32,
    pub map: String,
    pub action: String,
    pub phase: String,
    pub value: String,
    pub handlers: Vec<PlayInputHandler>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayInputHandler {
    pub event: String,
    pub owner: String,
    pub execution_order: i32,
    pub method: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct PlayInputActionKey {
    pub user: u32,
    pub map: String,
    pub action: String,
}

impl PlayInputAction {
    pub fn key(&self) -> PlayInputActionKey {
        PlayInputActionKey {
            user: self.user,
            map: self.map.clone(),
            action: self.action.clone(),
        }
    }
}
