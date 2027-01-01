//! Direct bridge between `Input` (context stack, cursor ownership,
//! UI action map arbitration, prompts, multi-tap click tracking) and
//! `acacia-ui-input`, with no dependency on `acacia-ui-api`.

#[cfg(feature = "action-maps")]
mod prompts;

#[cfg(feature = "action-maps")]
use acacia_core::Vector2;
use acacia_input_core::cursor::{CursorRequest, CursorState};

use crate::engine::InputState;
use crate::hash::HashSet;
use crate::multi_tap::MultiTapSample;

/// Directional or sequential focus navigation intent resolved by `UI/Navigate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UINavigateDirection {
    Up,
    Down,
    Left,
    Right,
    Next,
    Previous,
}

/// High-level category of the active UI-driving input device.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InputDeviceKind {
    #[default]
    KeyboardMouse = 0,
    Gamepad = 1,
    Touch = 2,
    Other = 3,
}

/// Resolved binding display label and glyph asset for an authored `<kbd acacia-input-action>` element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionPromptInfo {
    pub action: String,
    pub scheme: Option<String>,
    pub active_scheme: Option<String>,
    pub device_id: Option<u32>,
    pub device_kind: InputDeviceKind,
    pub control_path: Option<String>,
    pub display_name: String,
    pub glyph_asset_id: Option<[u8; 16]>,
}

/// Per-window UI context claim and cursor request submitted onto `Input`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UIWindowContextClaim {
    pub window: u64,
    pub focused: bool,
    pub modal_active: bool,
    pub text_input_claimed: bool,
    pub claims_all_keys: bool,
    pub claimed_keys: Vec<String>,
    pub owns_pointer: bool,
    pub cursor_request: Option<CursorRequest>,
    /// The UI's on-screen keyboard is open on the window for the game's text
    /// sessions. It takes Enter and Escape, and reports the player's submit or
    /// cancel to the sessions itself.
    pub osk_types_for_game: bool,
}

/// Snapshot of keyboard arbitration computed from `Input`'s active
/// contexts and action maps for one window.
#[derive(Clone, Debug, Default)]
pub struct UIKeyboardArbitration {
    pub ui_map_active: bool,
    pub blocks_all_keyboard: bool,
    pub blocked_controls: HashSet<String>,
    pub non_rebindable_text_edit: bool,
    pub default_non_ui_claims_enter: bool,
    pub default_non_ui_claims_space: bool,
    pub default_non_ui_claims_escape: bool,
}

/// The controls a rebind captured, by control path. A press that picks a
/// binding, or cancels the pick, is no input to the UI: it shows none of it,
/// up to and including the release.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UICapturedControls {
    /// Captured before the latest poll, and still held when it began.
    pub held: HashSet<String>,
    /// Captured by a press the latest poll read.
    pub pressed: HashSet<String>,
}

/// Semantic UI keyboard actions resolved for a single key press.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UIResolvedKeyActions {
    pub submit: bool,
    pub submit_activate: bool,
    pub submit_is_newline: bool,
    pub cancel: bool,
    pub navigation: Option<UINavigateDirection>,
}

/// Non-window UI intent actions polled from `Input` (for example from a
/// gamepad or provider driving the `"UI"` action map).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UIPolledActions {
    pub navigation: Option<UINavigateDirection>,
    pub submit: bool,
    pub submit_from_keyboard: bool,
    pub submit_is_newline: bool,
    pub cancel: bool,
    pub cancel_from_keyboard: bool,
    pub nav_from_keyboard: bool,
}

#[cfg(not(feature = "action-maps"))]
#[derive(Clone, Debug)]
pub(crate) struct FallbackCursorEntry {
    pub(crate) role: FallbackCursorRole,
    pub(crate) priority: i32,
    pub(crate) window: u64,
    pub(crate) owns_pointer: bool,
    pub(crate) cursor: Option<CursorRequest>,
}

#[cfg(not(feature = "action-maps"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FallbackCursorRole {
    ScriptCursor,
    UIPointer,
    UIModal,
}

impl InputState {
    /// Installs the default `"UI"` action map (`UI/Navigate`, `UI/Submit`,
    /// `UI/Cancel`) on demand when UI input is active.
    pub fn enable_ui_actions(&mut self) {
        self.ui_actions_enabled = true;
        #[cfg(feature = "action-maps")]
        crate::ui_actions::ensure_ui_action_map(&mut self.action_maps);
    }

    /// Registers `window` as a known window for cursor resolution.
    pub fn register_cursor_window(&mut self, window: u64) {
        self.known_cursor_windows.insert(window);
    }

    /// Sets or clears the script's cursor request for `window`: the picture of
    /// `Cursor.SetCursor` or the shape of `Cursor.SetIcon`, each replacing the other.
    pub fn set_script_cursor_request(&mut self, window: u64, request: Option<CursorRequest>) {
        self.known_cursor_windows.insert(window);
        #[cfg(feature = "action-maps")]
        {
            let role = crate::context::SystemContextRole::ScriptCursor { window };
            if let Some(cursor) = request {
                let descriptor = crate::context::InputContextDescriptor {
                    name: format!("script.cursor.{window}"),
                    priority: 50,
                    map: "__script.cursor".to_owned(),
                    blocking: crate::context::InputBlocking::None,
                };
                let policy = crate::context::ContextPolicy {
                    owns_pointer: true,
                    cursor: Some(cursor),
                    window: Some(window),
                    ..Default::default()
                };
                let _ = self.primary_mut().context_stack.upsert_system(role, descriptor, policy);
            } else {
                let _ = self.primary_mut().context_stack.remove_system(&role);
            }
        }
        #[cfg(not(feature = "action-maps"))]
        {
            self.upsert_fallback_cursor(FallbackCursorRole::ScriptCursor, 50, window, request.is_some(), request);
        }
    }

    /// The script's cursor request for `window` that
    /// [`Self::set_script_cursor_request`] last set, while it stands.
    pub fn script_cursor_request(&self, window: u64) -> Option<&CursorRequest> {
        #[cfg(feature = "action-maps")]
        {
            let role = crate::context::SystemContextRole::ScriptCursor { window };
            let mut contexts = self.primary().context_stack.iter();
            contexts
                .find(|context| context.system_role.as_ref() == Some(&role))?
                .cursor_request()
        }
        #[cfg(not(feature = "action-maps"))]
        {
            let mut entries = self.fallback_cursor_contexts.iter();
            entries
                .find(|entry| entry.role == FallbackCursorRole::ScriptCursor && entry.window == window)?
                .cursor
                .as_ref()
        }
    }

    /// Synchronizes input contexts and cursor requests reported by UI canvases.
    pub fn apply_ui_context_claims(&mut self, claims: &[UIWindowContextClaim]) {
        for claim in claims {
            self.known_cursor_windows.insert(claim.window);
        }
        self.text_sessions.osk_open = claims.iter().any(|claim| claim.osk_types_for_game);
        #[cfg(feature = "action-maps")]
        {
            use crate::context::{ContextPolicy, InputBlocking, InputContextDescriptor, SystemContextRole};
            let active_windows: Vec<u64> = claims.iter().map(|c| c.window).collect();
            let stale_roles: Vec<SystemContextRole> = self
                .primary()
                .context_stack
                .iter()
                .filter_map(|ctx| match &ctx.system_role {
                    Some(
                        role @ (SystemContextRole::UIPointer { window }
                        | SystemContextRole::UIFocus { window }
                        | SystemContextRole::UITextInput { window }
                        | SystemContextRole::UIModal { window }),
                    ) if !active_windows.contains(window) => Some(role.clone()),
                    _ => None,
                })
                .collect();
            for role in stale_roles {
                let _ = self.primary_mut().context_stack.remove_system(&role);
            }

            for claim in claims {
                let window = claim.window;
                if claim.modal_active {
                    let _ = self.primary_mut().context_stack.upsert_system(
                        SystemContextRole::UIModal { window },
                        InputContextDescriptor {
                            name: format!("ui.modal.{window}"),
                            priority: 300,
                            map: "UI".to_owned(),
                            blocking: InputBlocking::All,
                        },
                        ContextPolicy {
                            blocks_keyboard: true,
                            owns_pointer: true,
                            cursor: None,
                            window: Some(window),
                            ..Default::default()
                        },
                    );
                } else {
                    let _ = self
                        .primary_mut()
                        .context_stack
                        .remove_system(&SystemContextRole::UIModal { window });
                }

                if claim.text_input_claimed {
                    let _ = self.primary_mut().context_stack.upsert_system(
                        SystemContextRole::UITextInput { window },
                        InputContextDescriptor {
                            name: format!("ui.text_input.{window}"),
                            priority: 200,
                            map: "UI".to_owned(),
                            blocking: InputBlocking::BoundControls,
                        },
                        ContextPolicy {
                            blocks_keyboard: true,
                            text_input: true,
                            window: Some(window),
                            ..Default::default()
                        },
                    );
                } else {
                    let _ = self
                        .primary_mut()
                        .context_stack
                        .remove_system(&SystemContextRole::UITextInput { window });
                }

                if claim.focused || claim.claims_all_keys || !claim.claimed_keys.is_empty() {
                    let _ = self.primary_mut().context_stack.upsert_system(
                        SystemContextRole::UIFocus { window },
                        InputContextDescriptor {
                            name: format!("ui.focus.{window}"),
                            priority: 100,
                            map: "UI".to_owned(),
                            blocking: InputBlocking::BoundControls,
                        },
                        ContextPolicy {
                            blocks_keyboard: claim.claims_all_keys,
                            claims_all_keys: claim.claims_all_keys,
                            claimed_keys: claim.claimed_keys.clone(),
                            window: Some(window),
                            ..Default::default()
                        },
                    );
                } else {
                    let _ = self
                        .primary_mut()
                        .context_stack
                        .remove_system(&SystemContextRole::UIFocus { window });
                }

                if claim.owns_pointer {
                    let priority = if claim.modal_active { 310 } else { 250 };
                    let _ = self.primary_mut().context_stack.upsert_system(
                        SystemContextRole::UIPointer { window },
                        InputContextDescriptor {
                            name: format!("ui.pointer.{window}"),
                            priority,
                            map: "__ui.pointer".to_owned(),
                            blocking: InputBlocking::None,
                        },
                        ContextPolicy {
                            owns_pointer: true,
                            cursor: claim.cursor_request.clone(),
                            window: Some(window),
                            ..Default::default()
                        },
                    );
                } else {
                    let _ = self
                        .primary_mut()
                        .context_stack
                        .remove_system(&SystemContextRole::UIPointer { window });
                }
            }
        }
        #[cfg(not(feature = "action-maps"))]
        {
            self.fallback_cursor_contexts.retain(|entry| {
                entry.role == FallbackCursorRole::ScriptCursor
                    || claims.iter().any(|claim| claim.window == entry.window)
            });
            for claim in claims {
                let window = claim.window;
                self.upsert_fallback_cursor(FallbackCursorRole::UIModal, 300, window, claim.modal_active, None);
                let pointer_priority = if claim.modal_active { 310 } else { 250 };
                self.upsert_fallback_cursor(
                    FallbackCursorRole::UIPointer,
                    pointer_priority,
                    window,
                    claim.owns_pointer,
                    claim.cursor_request.clone(),
                );
            }
        }
    }

    /// Resolves window cursor appearances from the active input contexts into [`CursorState`].
    pub fn resolve_window_cursors(&mut self, cursor: &mut CursorState, custom_images: bool) {
        self.custom_cursor_images = custom_images;
        if self.known_cursor_windows.is_empty() {
            self.known_cursor_windows.insert(0);
        }
        let windows: Vec<u64> = self.known_cursor_windows.iter().copied().collect();
        for window in windows {
            let resolved = self.resolved_cursor_for_window(window).cloned();
            cursor.set_window_appearance(window, resolved.as_ref(), custom_images);
        }
    }

    fn resolved_cursor_for_window(&self, window: u64) -> Option<&CursorRequest> {
        #[cfg(feature = "action-maps")]
        {
            self.primary().context_stack.resolve_cursor_for_window(window)
        }
        #[cfg(not(feature = "action-maps"))]
        {
            self.fallback_cursor_contexts
                .iter()
                .filter(|entry| entry.owns_pointer && entry.window == window)
                .max_by_key(|entry| entry.priority)
                .and_then(|entry| entry.cursor.as_ref())
        }
    }

    #[cfg(not(feature = "action-maps"))]
    fn upsert_fallback_cursor(
        &mut self,
        role: FallbackCursorRole,
        priority: i32,
        window: u64,
        present: bool,
        cursor: Option<CursorRequest>,
    ) {
        self.fallback_cursor_contexts
            .retain(|entry| !(entry.role == role && entry.window == window));
        if present {
            self.fallback_cursor_contexts.push(FallbackCursorEntry {
                role,
                priority,
                window,
                owns_pointer: true,
                cursor,
            });
        }
    }

    /// Active control scheme name for the primary user, when action maps are enabled.
    pub fn active_scheme_name(&self) -> Option<String> {
        #[cfg(feature = "action-maps")]
        {
            self.primary().active_scheme.clone()
        }
        #[cfg(not(feature = "action-maps"))]
        {
            None
        }
    }

    /// High-level device category driving UI input for the primary user:
    /// its active control scheme's; else that of the device it pressed last,
    /// while the device is still its own; else, until it presses anything,
    /// that of its paired devices, then of the connected ones in the
    /// providers' order.
    pub fn active_device_kind(&self) -> InputDeviceKind {
        #[cfg(feature = "action-maps")]
        {
            prompts::detect_active_device_kind(self, self.primary().active_scheme.as_deref())
        }
        #[cfg(not(feature = "action-maps"))]
        {
            InputDeviceKind::KeyboardMouse
        }
    }

    /// Resolves display label and glyph asset metadata for `action` (and an
    /// optional explicit `scheme` override).
    pub fn resolve_action_prompt(&self, action: &str, scheme: Option<&str>) -> Option<ActionPromptInfo> {
        #[cfg(feature = "action-maps")]
        {
            prompts::resolve_action_prompt(self, action, scheme)
        }
        #[cfg(not(feature = "action-maps"))]
        {
            let _ = (action, scheme);
            None
        }
    }

    /// Computes keyboard arbitration rules for UI routing on `window`.
    pub fn ui_keyboard_arbitration(&self, window: u64) -> UIKeyboardArbitration {
        #[cfg(feature = "action-maps")]
        {
            let primary = self.users.primary();
            let state = self.users.get(primary).expect("primary user exists");
            let effective = state.scratch.effective_maps.as_ref().unwrap_or(&self.action_maps);
            let scheme = state.active_scheme.as_deref().unwrap_or("");
            let arb = crate::mapping::ui_keyboard_arbitration(effective, &state.context_stack, Some(scheme), window);

            let claims_key_on_non_ui_default = |path: &str| -> bool {
                if arb.ui_map_active {
                    return false;
                }
                effective
                    .maps
                    .values()
                    .filter(|map| map.name != "UI" && map.default)
                    .any(|map| {
                        map.bindings
                            .values()
                            .flatten()
                            .filter(|b| b.scheme.is_empty() || b.scheme == scheme)
                            .any(|b| binding_mentions_path(&b.source, path))
                    })
            };

            UIKeyboardArbitration {
                ui_map_active: arb.ui_map_active,
                blocks_all_keyboard: arb.blocks_all_keyboard,
                blocked_controls: arb.blocked_controls,
                non_rebindable_text_edit: arb.non_rebindable_text_edit,
                default_non_ui_claims_enter: claims_key_on_non_ui_default("Keyboard/Enter"),
                default_non_ui_claims_space: claims_key_on_non_ui_default("Keyboard/Space"),
                default_non_ui_claims_escape: claims_key_on_non_ui_default("Keyboard/Escape"),
            }
        }
        #[cfg(not(feature = "action-maps"))]
        {
            let _ = window;
            UIKeyboardArbitration::default()
        }
    }

    /// The controls the UI must hide in the frame the latest poll read.
    pub fn ui_captured_controls(&self) -> UICapturedControls {
        #[cfg(feature = "action-maps")]
        {
            self.rebind_suppression.captured.clone()
        }
        #[cfg(not(feature = "action-maps"))]
        {
            UICapturedControls::default()
        }
    }

    /// Resolves `UI/Submit`, `UI/Cancel`, and `UI/Navigate` for one keyboard press.
    pub fn resolve_ui_keyboard_actions(
        &self,
        arb: &UIKeyboardArbitration,
        key_name: &str,
        control_path: &str,
        shift: bool,
    ) -> UIResolvedKeyActions {
        #[cfg(feature = "action-maps")]
        {
            let primary = self.users.primary();
            let state = self.users.get(primary).expect("primary user exists");
            let effective = state.scratch.effective_maps.as_ref().unwrap_or(&self.action_maps);
            let scheme = state.active_scheme.as_deref().unwrap_or("");

            let submit_id = effective.action_id(crate::ui_actions::UI_SUBMIT_KEY);
            let cancel_id = effective.action_id(crate::ui_actions::UI_CANCEL_KEY);
            let nav_id = effective.action_id(crate::ui_actions::UI_NAVIGATE_KEY);

            let submit_is_newline = matches!(key_name, "Enter" | "NumpadEnter") && !arb.default_non_ui_claims_enter;
            let submit = if arb.ui_map_active {
                submit_id
                    .is_some_and(|id| crate::ui_actions::matches_ui_button_path(effective, id, scheme, control_path))
            } else {
                matches!(key_name, "Enter" | "NumpadEnter") && !arb.default_non_ui_claims_enter
            };
            let space_activate =
                key_name == "Space" && !arb.non_rebindable_text_edit && !arb.default_non_ui_claims_space;
            let submit_activate = submit || space_activate;

            let cancel = if arb.ui_map_active {
                cancel_id
                    .is_some_and(|id| crate::ui_actions::matches_ui_button_path(effective, id, scheme, control_path))
            } else {
                key_name == "Escape" && !arb.default_non_ui_claims_escape
            };

            let navigation = if arb.ui_map_active {
                nav_id.and_then(|id| {
                    crate::ui_actions::match_ui_navigate_path(effective, id, scheme, control_path, shift)
                })
            } else {
                raw_navigation(key_name, shift)
            };

            UIResolvedKeyActions {
                submit,
                submit_activate,
                submit_is_newline,
                cancel,
                navigation,
            }
        }
        #[cfg(not(feature = "action-maps"))]
        {
            let _ = (arb, control_path);
            let submit = matches!(key_name, "Enter" | "NumpadEnter");
            UIResolvedKeyActions {
                submit,
                submit_activate: submit || key_name == "Space",
                submit_is_newline: submit,
                cancel: key_name == "Escape",
                navigation: raw_navigation(key_name, shift),
            }
        }
    }

    /// Reads gamepad/provider-driven `UI/Navigate`, `UI/Submit`, and `UI/Cancel`
    /// transitions recorded during the latest `input_poll`.
    pub fn poll_ui_intent_actions(&mut self) -> UIPolledActions {
        #[cfg(feature = "action-maps")]
        {
            let mut out = UIPolledActions::default();
            let nav_id = self.action_maps.action_id(crate::ui_actions::UI_NAVIGATE_KEY);
            let submit_id = self.action_maps.action_id(crate::ui_actions::UI_SUBMIT_KEY);
            let cancel_id = self.action_maps.action_id(crate::ui_actions::UI_CANCEL_KEY);
            let frame = self.frame;

            let primary = self.users.primary();
            let state = self.users.get(primary).expect("primary user exists");
            let ui_active = state.scratch.active_maps.iter().any(|m| m.name == "UI");
            if !ui_active {
                self.prev_ui_nav_direction = None;
                return out;
            }

            let is_keyboard_device = |dev: Option<crate::InputDeviceId>| -> bool {
                dev.and_then(|id| self.physical.get(id))
                    .is_some_and(|d| d.layouts.contains("Keyboard"))
            };

            if let Some(id) = submit_id
                && state.intent_log.was_pressed_this_frame(id, frame)
            {
                out.submit = true;
                out.submit_from_keyboard = is_keyboard_device(state.intent_log.action_device(id));
                out.submit_is_newline = out.submit_from_keyboard
                    && self
                        .interner
                        .lookup("Keyboard/Enter")
                        .is_some_and(|ctrl| self.raw_state.keyboard.is_held(crate::ControlId(ctrl)));
            }
            if let Some(id) = cancel_id
                && state.intent_log.was_pressed_this_frame(id, frame)
            {
                out.cancel = true;
                out.cancel_from_keyboard = is_keyboard_device(state.intent_log.action_device(id));
            }
            if let Some(id) = nav_id {
                let val = state.intent_log.current_value(id);
                let next_dir = match val {
                    crate::InputValue::Vector2(Vector2 { x, y }) => {
                        let threshold = if self.prev_ui_nav_direction.is_some() {
                            0.35
                        } else {
                            0.5
                        };
                        vector2_to_direction(x, y, threshold)
                    }
                    _ => None,
                };
                let pressed_now = state.intent_log.was_pressed_this_frame(id, frame);
                let dir = match next_dir {
                    Some(d) if pressed_now || self.prev_ui_nav_direction != Some(d) => Some(d),
                    _ => None,
                };
                if let Some(d) = dir {
                    out.navigation = Some(d);
                    out.nav_from_keyboard = is_keyboard_device(state.intent_log.action_device(id));
                }
                self.prev_ui_nav_direction = next_dir;
            }
            out
        }
        #[cfg(not(feature = "action-maps"))]
        {
            UIPolledActions::default()
        }
    }

    /// Updates multi-tap double-click limits from the platform window feed.
    pub fn set_double_click_thresholds(&mut self, interval_secs: f64, slop_logical: f32) {
        self.multi_tap.set_thresholds(interval_secs, slop_logical);
    }

    /// Clears click streaks for all pointers on `window` (e.g. on focus loss).
    pub fn reset_window_click_streaks(&mut self, window: u64) {
        self.multi_tap.reset_window(window);
    }

    /// Current active click count for `pointer` on `window`.
    pub fn active_pointer_click_count(&self, window: u64, pointer: u64) -> u32 {
        self.multi_tap.active_count(window, pointer)
    }

    /// Advances multi-tap click tracking with `sample` and returns the resulting click count.
    pub fn advance_pointer_click_count(&mut self, sample: MultiTapSample) -> u32 {
        self.multi_tap.advance(sample)
    }

    /// Breaks any active click streak for `pointer` on `window`.
    pub fn cancel_pointer_click_streak(&mut self, window: u64, pointer: u64) {
        self.multi_tap.cancel_pointer(window, pointer);
    }
}

fn raw_navigation(key: &str, shift: bool) -> Option<UINavigateDirection> {
    match key {
        "Tab" if shift => Some(UINavigateDirection::Previous),
        "Tab" => Some(UINavigateDirection::Next),
        "ArrowLeft" => Some(UINavigateDirection::Left),
        "ArrowRight" => Some(UINavigateDirection::Right),
        "ArrowUp" => Some(UINavigateDirection::Up),
        "ArrowDown" => Some(UINavigateDirection::Down),
        _ => None,
    }
}

#[cfg(feature = "action-maps")]
fn vector2_to_direction(x: f32, y: f32, threshold: f32) -> Option<UINavigateDirection> {
    if x.abs() >= y.abs() {
        if x >= threshold {
            Some(UINavigateDirection::Right)
        } else if x <= -threshold {
            Some(UINavigateDirection::Left)
        } else {
            None
        }
    } else if y >= threshold {
        Some(UINavigateDirection::Up)
    } else if y <= -threshold {
        Some(UINavigateDirection::Down)
    } else {
        None
    }
}

#[cfg(feature = "action-maps")]
fn binding_mentions_path(source: &crate::mapping::BindingSource, path: &str) -> bool {
    use crate::mapping::{BindingSource, CompositeBinding};
    match source {
        BindingSource::Simple { path: p } => p.eq_ignore_ascii_case(path),
        BindingSource::Usage { usage } => {
            (usage == "Submit" && path.eq_ignore_ascii_case("Keyboard/Enter"))
                || (usage == "Cancel" && path.eq_ignore_ascii_case("Keyboard/Escape"))
        }
        BindingSource::Composite(comp) => match comp {
            CompositeBinding::TwoKey { negative, positive } => {
                negative.eq_ignore_ascii_case(path) || positive.eq_ignore_ascii_case(path)
            }
            CompositeBinding::Directions { up, down, left, right } => {
                up.eq_ignore_ascii_case(path)
                    || down.eq_ignore_ascii_case(path)
                    || left.eq_ignore_ascii_case(path)
                    || right.eq_ignore_ascii_case(path)
            }
            CompositeBinding::OneModifier { binding, .. } => binding.eq_ignore_ascii_case(path),
            CompositeBinding::TwoModifier { binding, .. } => binding.eq_ignore_ascii_case(path),
        },
    }
}

#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/ui_bridge/mod.rs"]
mod tests;
