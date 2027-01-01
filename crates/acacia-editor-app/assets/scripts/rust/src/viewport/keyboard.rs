use super::*;
use acacia_core::engine::window_id_from_raw;
use acacia_editor_host::viewport_input::{GameKey, ViewportKeyAction, frame_selection};
use acacia_editor_protocol::viewport::ToolModifiers;
use acacia_window::{PointerId, WindowInputFrames, WindowKeyPress, WindowTextEvent, Windows};

use crate::presentation::SHOWN;

impl Viewport {
    /// Runs the keys of the focused view, and the wheel over a view.
    /// World tools receive only unclaimed presses and the releases of keys
    /// they received. Game input retains its separate routing policy.
    pub fn keyboard(
        &mut self,
        frames: &WindowInputFrames,
        windows: Option<&Windows>,
        doc: &Document<'_>,
        session: &SessionHandle,
        claimed: &crate::key_claims::KeyClaims,
    ) {
        if self.hovered.is_some_and(|(_, _, element)| !is_live(doc, element)) {
            self.hovered = None;
        }
        let mut panning_wheel = false;
        if let Some((View::Game, window, _)) = self.hovered {
            let window = window_id_from_raw(window);
            if let Some(frame) = frames.get(window).filter(|frame| !frame.focus_lost())
                && frame.modifiers().shift
            {
                let delta = crate::wheel::travel(frame, windows, window);
                if delta != [0.0; 2] {
                    self.game.pan_wheel(session, delta);
                    panning_wheel = true;
                }
            }
        }
        if let Some((View::World, window, _)) = self.hovered {
            let window = window_id_from_raw(window);
            if let Some(frame) = frames.get(window).filter(|frame| !frame.focus_lost()) {
                // The host zooms by the logical pixels the wheel carries, which
                // is what Slint's viewport hands it, whether or not the window
                // has the keyboard.
                let dy = crate::wheel::travel(frame, windows, window)[1];
                if dy != 0.0 {
                    session.with_services(move |services| {
                        services.render().zoom_viewport(dy);
                        services.render().request_viewport(1);
                    });
                }
            }
        }
        let Some(focus) = self.focus.clone() else {
            return;
        };
        let alive = is_live(doc, focus.element);
        let frame = frames.get(window_id_from_raw(focus.window));
        let game_stopped = focus.view == View::Game && !session.read().snapshot.play_session_state.is_active();
        if !alive || game_stopped || frame.is_some_and(|frame| !frame.focused() || frame.focus_lost()) {
            self.release(session);
            return;
        }
        let Some(frame) = frame else {
            return;
        };
        let mut keys = frame
            .key_transitions()
            .iter()
            .filter(|key| {
                if focus.view == View::Game {
                    return true;
                }
                if key.pressed {
                    if claimed.contains(&key.control_path, key.modifiers)
                        || key.modifiers.control
                        || key.modifiers.meta
                        || key.modifiers.alt
                    {
                        return false;
                    }
                    self.world_keys.insert(key.control_path.clone());
                    true
                } else {
                    self.world_keys.remove(&key.control_path)
                }
            })
            .cloned()
            .collect::<Vec<_>>();
        if focus.view == View::Game {
            keys.retain(|key| !key.pressed);
            keys.extend(
                frame
                    .key_presses()
                    .iter()
                    .map(|press| acacia_window::WindowKeyTransition {
                        control_path: press.control_path.clone(),
                        pressed: true,
                        modifiers: press.modifiers,
                        pointer_sequence: press.pointer_sequence,
                        key_sequence: press.key_sequence,
                        text_before: press.text_before,
                        focus_lost_cancel: false,
                    }),
            );
            keys.sort_by_key(|key| key.key_sequence);
        }
        // The keys that show another game of Play stay with the editor, or
        // the game they lead to would hear them.
        let several = crate::play_games::several(&session.read().snapshot);
        let sequences = |which: fn(&WindowKeyPress) -> bool| -> Vec<usize> {
            let presses = frame.key_presses().iter().filter(|press| which(press));
            presses.map(|press| press.key_sequence).collect()
        };
        let repeats = sequences(|press| press.repeat);
        let taken = if several {
            sequences(crate::menus::model::shows_another_game)
        } else {
            Vec::new()
        };
        // The game takes the window's text as the platform reported it:
        // what it committed and what it composes, in the order it came.
        let text = if focus.view == View::Game {
            frame.text_events().to_vec()
        } else {
            Vec::new()
        };
        // The wheel over the focused Game View reaches the game, as a built
        // game's window takes it, with the deltas the platform reported.
        let wheel = match self.hovered {
            Some((View::Game, window, element))
                if focus.view == View::Game && window == focus.window && element == focus.element && !panning_wheel =>
            {
                frame
                    .pointer(PointerId::MOUSE)
                    .map_or([0.0, 0.0], |pointer| pointer.wheel())
            }
            _ => [0.0, 0.0],
        };
        // A game holding the cursor reads the mouse's raw motion, which goes on
        // where a locked cursor stays put, as a built game's window reads it.
        let motion = if focus.view == View::Game && self.game_cursor().is_some_and(|cursor| cursor.is_held()) {
            frame
                .pointer(PointerId::MOUSE)
                .map_or([0.0, 0.0], |pointer| pointer.motion())
        } else {
            [0.0, 0.0]
        };
        if keys.is_empty() && text.is_empty() && wheel == [0.0, 0.0] && motion == [0.0, 0.0] {
            return;
        }
        session.with_services(move |services| {
            if !services.input_focus().borrow().owns(&focus.owner, &focus.claim) {
                return;
            }
            if focus.view == View::Game {
                let mut session = services.session().borrow_mut();
                if !session.play_session_state().is_active() {
                    return;
                }
                let mut input = services.viewport_input().borrow_mut();
                let mut typed = String::new();
                let mut text = text.into_iter().enumerate().peekable();
                for key in keys {
                    while let Some((_, event)) = text.next_if(|(index, _)| *index < key.text_before) {
                        if let WindowTextEvent::KeyText(text) = event {
                            typed.push_str(&text);
                        } else {
                            input.forward_game_text(&mut session, event);
                        }
                    }
                    // Shift+Escape frees the game's cursor and stays with the
                    // editor; plain Escape reaches the game, as in a build.
                    if key.pressed && key.modifiers.shift && key.control_path == "Keyboard/Escape" {
                        let _ = session.free_play_cursor();
                        typed.clear();
                        continue;
                    }
                    let Some(control) = key.control_path.strip_prefix("Keyboard/") else {
                        continue;
                    };
                    let action = if !key.pressed {
                        GameKey::Up
                    } else if taken.contains(&key.key_sequence) {
                        GameKey::Taken
                    } else {
                        GameKey::Down {
                            typed: &typed,
                            repeat: repeats.contains(&key.key_sequence),
                        }
                    };
                    input.forward_game_key(&mut session, control, action);
                    typed.clear();
                }
                for (_, event) in text {
                    input.forward_game_text(&mut session, event);
                }
                if wheel != [0.0, 0.0] {
                    input.forward_game_wheel(&mut session, wheel);
                }
                if motion != [0.0, 0.0] {
                    input.forward_game_motion(&mut session, motion);
                }
            } else {
                for key in keys {
                    let Some(name) = key.control_path.strip_prefix("Keyboard/") else {
                        continue;
                    };
                    if name == "Escape" && key.pressed {
                        if let Some(result) = services.escape_world_view() {
                            services
                                .render()
                                .refresh_editor(&mut services.session().borrow_mut(), &result.refresh_hints);
                        }
                        continue;
                    }
                    let modifiers = ToolModifiers {
                        shift: key.modifiers.shift,
                        control: key.modifiers.control,
                        alt: key.modifiers.alt,
                        meta: key.modifiers.meta,
                    };
                    if services.extension_tool_key(name, key.pressed, modifiers) {
                        continue;
                    }
                    let action = services.viewport_input().borrow_mut().key(name, key.pressed);
                    match action {
                        ViewportKeyAction::Frame => {
                            frame_selection(&mut services.session().borrow_mut(), services.render())
                        }
                        ViewportKeyAction::Tool(tool) => {
                            if let Err(error) = toolbar::tool(services, tool.id()) {
                                services.session().borrow_mut().push_console_entry(
                                    acacia_editor::state::ConsoleEntry::error(error.to_string(), "viewport"),
                                );
                            }
                        }
                        ViewportKeyAction::None => {}
                    }
                }
            }
        });
    }
}

pub(super) fn is_live(doc: &Document<'_>, element: Entity) -> bool {
    doc.get_element(element).is_some_and(|el| {
        el.check_visibility(SHOWN)
            && el.enabled()
            && acacia_ui_mount::engine::element_layout_rect(&el)
                .is_some_and(|rect| rect.width > 0.0 && rect.height > 0.0)
    })
}
