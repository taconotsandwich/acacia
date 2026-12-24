use acacia_editor::play::PlayComposition;
use acacia_editor::session::EditorSession;
use acacia_window::WindowTextEvent;

use super::ViewportInput;

/// What a key did over the focused Game View.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameKey<'a> {
    /// It went down and typed `typed`; `repeat` for a press the platform
    /// repeats while the key stays down.
    Down {
        typed: &'a str,
        repeat: bool,
    },
    /// It went down in a chord the editor takes for itself.
    Taken,
    Up,
}

/// How far the text the platform composes over the Game View is the focused
/// game's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum GameComposition {
    /// The platform composes nothing.
    #[default]
    Closed,
    /// The focused game takes what the platform composes.
    Open,
    /// What the platform composes began outside the focused game.
    Lost,
}

impl ViewportInput {
    /// Tell the focused game what `key` did. A key that went down in another
    /// game, or that the editor took, does nothing in this one until it goes
    /// down again.
    pub fn forward_game_key(&mut self, session: &mut EditorSession, control: &str, key: GameKey<'_>) {
        let game = self.follow_focused_game(session);
        let (typed, repeat) = match key {
            GameKey::Down { typed, repeat } => (typed, repeat),
            GameKey::Taken => {
                self.play_key_games.insert(control.to_owned(), None);
                if self.play_keys.iter().any(|held| held == control) {
                    let held = self.game_control(control, false);
                    let _ = session.send_play_input(&held);
                }
                return;
            }
            GameKey::Up => {
                let began = self.play_key_games.remove(control);
                if game.is_some() && began.is_none_or(|began| began == game) {
                    let held = self.game_control(control, false);
                    let _ = session.send_play_input(&held);
                }
                return;
            }
        };
        let began = self.play_key_games.entry(control.to_owned()).or_insert(game);
        if !repeat {
            *began = game;
        }
        if game.is_none() || *began != game {
            return;
        }
        let held = self.game_control(control, true);
        let _ = if typed.is_empty() {
            session.send_play_input(&held).map(drop)
        } else {
            session.send_play_key_text(control, typed)
        };
    }

    /// Hand the focused game the text the window reported, and what it
    /// composes. What another game's composition still brings is dropped.
    pub fn forward_game_text(&mut self, session: &mut EditorSession, event: WindowTextEvent) {
        let playing = self.follow_focused_game(session).is_some();
        let began = if playing {
            GameComposition::Open
        } else {
            GameComposition::Lost
        };
        let (composition, reaches) = match (&event, self.composition) {
            (WindowTextEvent::KeyText(_), composition) => (composition, true),
            (WindowTextEvent::CompositionStarted, _) => (began, true),
            (WindowTextEvent::CompositionEnded, composition) => {
                (GameComposition::Closed, composition != GameComposition::Lost)
            }
            (_, GameComposition::Lost) => (GameComposition::Lost, false),
            (WindowTextEvent::CompositionUpdated { .. }, _) => (began, true),
            (WindowTextEvent::Committed(_), composition) => (composition, true),
        };
        self.composition = composition;
        if !playing || !reaches {
            return;
        }
        let _ = match event {
            WindowTextEvent::KeyText(text) | WindowTextEvent::Committed(text) => {
                session.send_play_text(&text).map(drop)
            }
            WindowTextEvent::CompositionStarted => session.send_play_composition(PlayComposition::Started),
            WindowTextEvent::CompositionUpdated { text, selection } => {
                session.send_play_composition(PlayComposition::Updated { text, selection })
            }
            WindowTextEvent::CompositionEnded => session.send_play_composition(PlayComposition::Ended),
        };
    }

    /// Tell the focused game how far the wheel turned over its view.
    pub fn forward_game_wheel(&mut self, session: &mut EditorSession, delta: [f32; 2]) {
        if self.follow_focused_game(session).is_some() {
            let _ = session.send_play_scroll(delta);
        }
    }

    /// Tell the focused game how far the mouse moved while it held the cursor.
    pub fn forward_game_motion(&mut self, session: &mut EditorSession, delta: [f32; 2]) {
        if self.follow_focused_game(session).is_some() {
            let _ = session.send_play_mouse_motion(delta);
        }
    }

    /// Have the focused game let go of every key and button and end the text
    /// it composes, as the Game View gives up the editor's input.
    pub(crate) fn leave_game(&mut self, session: &mut EditorSession) {
        let playing = self.follow_focused_game(session).is_some();
        let composing = std::mem::take(&mut self.composition) == GameComposition::Open;
        let position = self.release_game_input();
        if !playing {
            return;
        }
        if composing {
            let _ = session.send_play_composition(PlayComposition::Ended);
        }
        if let Some([x, y]) = position {
            let _ = session.send_play_input(&[]);
            let _ = session.send_play_pointer(x, y, &[]);
        }
    }

    /// The focused game, unless it is headless and hears nothing of the Game
    /// View. Once it is another one than before, it holds nothing of what the
    /// keyboard and the pointer hold: the session let go of that in the game
    /// before.
    pub(super) fn follow_focused_game(&mut self, session: &EditorSession) -> Option<usize> {
        let focused = session.focused_play_instance();
        if self.play_game != focused {
            self.play_game = focused;
            self.play_keys.clear();
            self.play_buttons.clear();
            if self.composition == GameComposition::Open {
                self.composition = GameComposition::Lost;
            }
        }
        focused.filter(|game| session.play_instances()[*game].has_window())
    }
}

/// The name a built game reads a pointer button by, under `Mouse/`.
fn play_button_name(button: &str) -> Option<&'static str> {
    match button {
        "left" => Some("LeftButton"),
        "right" => Some("RightButton"),
        "middle" => Some("MiddleButton"),
        "back" => Some("Button4"),
        "forward" => Some("Button5"),
        _ => None,
    }
}

pub(super) fn update_play_buttons(buttons: &mut Vec<String>, button: &str, kind: &str) -> Vec<String> {
    if let Some(name) = play_button_name(button) {
        if kind == "down" {
            if !buttons.iter().any(|held| held == name) {
                buttons.push(name.to_string());
            }
        } else {
            buttons.retain(|held| held != name);
        }
    }
    buttons.clone()
}
