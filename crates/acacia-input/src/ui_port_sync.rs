//! Synchronizes `WindowFramesFeed`, action-map arbitration, multi-tap click
//! counts, shared pan/pinch/tap gestures, and resolved window cursors across
//! the [`UiInputPort`](acacia_ui_api::input_port::UiInputPort).

mod key_steps;
#[cfg(feature = "action-maps")]
mod prompts;

use std::sync::Arc;

use acacia_input_core::InputProvider;
use acacia_input_core::cursor::{CursorIcon, CursorRequest, CursorState, WindowCursorImage};
use acacia_input_core::window_feed::{
    FeedPointer, FeedPointerButton, FeedPointerKind, FeedPointerSample, FeedWheelPhase, FeedWheelUnit, WindowFeedFrame,
    WindowFramesFeed,
};
use acacia_ui_api::abi::UiUnitScalar;
use acacia_ui_api::ids::UiPointerId;
#[cfg(feature = "action-maps")]
use acacia_ui_api::input::UiActionModifiers;
use acacia_ui_api::input::{UiCursorIcon, UiPointerButton, UiPointerButtons, UiPointerType, UiWheelDeltaMode};
use acacia_ui_api::input_port::{
    UiCursorRequest, UiInputKeyStep, UiInputPointerFrame, UiInputPointerStep, UiInputPort, UiInputRay, UiInputWheel,
    UiInputWheelPhase, UiInputWindowFrame, UiWindowReport,
};
#[cfg(feature = "action-maps")]
use acacia_ui_api::navigation::UiFocusDirection;

#[cfg(all(test, feature = "action-maps"))]
use self::key_steps::build_key_steps_raw_for_test;
#[cfg(feature = "action-maps")]
use self::key_steps::{
    CHORD_MODIFIERS, FrameArbitration, binding_mentions_path, composition_from_feed, vector2_to_direction,
};
use self::key_steps::{build_key_steps_common, modifiers_from_feed};
use crate::gesture::SharedUiGesturePort;
use crate::plugin::InputResource;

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
    UiPointer,
    UiModal,
}

/// Converts a UI cursor icon enum into `acacia-input-core`'s [`CursorIcon`].
pub fn cursor_icon_from_ui(icon: UiCursorIcon) -> CursorIcon {
    match icon {
        UiCursorIcon::Default => CursorIcon::Default,
        UiCursorIcon::Pointer => CursorIcon::Pointer,
        UiCursorIcon::Text => CursorIcon::Text,
        UiCursorIcon::Crosshair => CursorIcon::Crosshair,
        UiCursorIcon::Move => CursorIcon::Move,
        UiCursorIcon::Grab => CursorIcon::Grab,
        UiCursorIcon::Grabbing => CursorIcon::Grabbing,
        UiCursorIcon::NotAllowed => CursorIcon::NotAllowed,
        UiCursorIcon::Wait => CursorIcon::Wait,
        UiCursorIcon::Progress => CursorIcon::Progress,
        UiCursorIcon::Help => CursorIcon::Help,
        UiCursorIcon::EwResize => CursorIcon::EwResize,
        UiCursorIcon::NsResize => CursorIcon::NsResize,
        UiCursorIcon::NeswResize => CursorIcon::NeswResize,
        UiCursorIcon::NwseResize => CursorIcon::NwseResize,
        UiCursorIcon::ColResize => CursorIcon::ColResize,
        UiCursorIcon::RowResize => CursorIcon::RowResize,
        UiCursorIcon::Hidden => CursorIcon::Hidden,
    }
}

/// Converts a UI cursor request into `acacia-input-core`'s [`CursorRequest`].
pub fn cursor_request_from_ui(request: &UiCursorRequest) -> CursorRequest {
    match request {
        UiCursorRequest::Icon(icon) => CursorRequest::Icon(cursor_icon_from_ui(*icon)),
        UiCursorRequest::Image {
            rgba,
            width,
            height,
            hotspot,
            fallback,
        } => {
            let fallback = cursor_icon_from_ui(*fallback);
            match WindowCursorImage::new(Arc::clone(rgba), *width, *height, *hotspot) {
                Some(image) => CursorRequest::Image { image, fallback },
                None => CursorRequest::Icon(fallback),
            }
        }
    }
}

fn pointer_type_from_feed(kind: FeedPointerKind) -> UiPointerType {
    match kind {
        FeedPointerKind::Mouse => UiPointerType::Mouse,
        FeedPointerKind::Touch => UiPointerType::Touch,
        FeedPointerKind::Pen => UiPointerType::Pen,
        FeedPointerKind::Ray => UiPointerType::Ray,
    }
}

fn pointer_button_from_feed(button: FeedPointerButton) -> Option<UiPointerButton> {
    match button {
        FeedPointerButton::Left => Some(UiPointerButton::Primary),
        FeedPointerButton::Right => Some(UiPointerButton::Secondary),
        FeedPointerButton::Middle => Some(UiPointerButton::Auxiliary),
        FeedPointerButton::Back => Some(UiPointerButton::Back),
        FeedPointerButton::Forward => Some(UiPointerButton::Forward),
        FeedPointerButton::None | FeedPointerButton::Other => None,
    }
}

fn pointer_buttons_from_mask(mask: u8) -> UiPointerButtons {
    let mut out = UiPointerButtons::EMPTY;
    if mask & 0x01 != 0 {
        out = out.with(UiPointerButtons::PRIMARY);
    }
    if mask & 0x02 != 0 {
        out = out.with(UiPointerButtons::SECONDARY);
    }
    if mask & 0x04 != 0 {
        out = out.with(UiPointerButtons::AUXILIARY);
    }
    if mask & 0x08 != 0 {
        out = out.with(UiPointerButtons::BACK);
    }
    if mask & 0x10 != 0 {
        out = out.with(UiPointerButtons::FORWARD);
    }
    out
}

fn wheel_from_feed(wheel: &acacia_input_core::window_feed::FeedWheel, scale: f32) -> UiInputWheel {
    UiInputWheel {
        phase: match wheel.phase {
            FeedWheelPhase::Started => UiInputWheelPhase::Started,
            FeedWheelPhase::Moved => UiInputWheelPhase::Moved,
            FeedWheelPhase::Ended => UiInputWheelPhase::Ended,
            FeedWheelPhase::Cancelled => UiInputWheelPhase::Cancelled,
        },
        travel: wheel.travel(scale),
        // A pixel report counts in physical pixels; the web counts it in the
        // page's own, which are logical window pixels here.
        raw_delta: match wheel.unit {
            FeedWheelUnit::Lines => wheel.delta,
            FeedWheelUnit::Pixels => wheel.travel(scale),
        },
        delta_mode: match wheel.unit {
            FeedWheelUnit::Lines => UiWheelDeltaMode::Line,
            FeedWheelUnit::Pixels => UiWheelDeltaMode::Pixel,
        },
    }
}

#[cfg(feature = "action-maps")]
#[derive(Clone, Copy, Debug, Default)]
struct ExtraUiActions {
    navigation: Option<UiFocusDirection>,
    submit: bool,
    submit_from_keyboard: bool,
    submit_is_newline: bool,
    cancel: bool,
    cancel_from_keyboard: bool,
    nav_from_keyboard: bool,
}

impl InputResource {
    /// Installs the default `"UI"` action map (`UI/Navigate`, `UI/Submit`,
    /// `UI/Cancel`) on demand when UI input is active.
    pub fn enable_ui_actions(&mut self) {
        self.ui_port_installed = true;
        #[cfg(feature = "action-maps")]
        crate::ui_actions::ensure_ui_action_map(&mut self.action_maps);
    }

    /// Sets or clears a script-owned cursor request (`Cursor.SetCursor`) for `window`.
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

    /// Synchronizes input contexts and cursor requests reported by UI canvases.
    pub fn apply_ui_reports(&mut self, reports: &[UiWindowReport]) {
        for report in reports {
            self.known_cursor_windows.insert(report.window);
        }
        #[cfg(feature = "action-maps")]
        {
            use crate::context::{ContextPolicy, InputBlocking, InputContextDescriptor, SystemContextRole};
            let active_windows: Vec<u64> = reports.iter().map(|r| r.window).collect();
            let stale_roles: Vec<SystemContextRole> = self
                .primary()
                .context_stack
                .iter()
                .filter_map(|ctx| match &ctx.system_role {
                    Some(
                        role @ (SystemContextRole::UiPointer { window }
                        | SystemContextRole::UiFocus { window }
                        | SystemContextRole::UiTextInput { window }
                        | SystemContextRole::UiModal { window }
                        | SystemContextRole::UiScreen { window, .. }),
                    ) if !active_windows.contains(window) => Some(role.clone()),
                    _ => None,
                })
                .collect();
            for role in stale_roles {
                let _ = self.primary_mut().context_stack.remove_system(&role);
            }

            let mut any_ui_text_input = false;
            for report in reports {
                let window = report.window;
                let stale_screens: Vec<SystemContextRole> = self
                    .primary()
                    .context_stack
                    .iter()
                    .filter_map(|ctx| match &ctx.system_role {
                        Some(role @ SystemContextRole::UiScreen { window: w, screen_id })
                            if *w == window && !report.screens.iter().any(|s| s.screen_id == *screen_id) =>
                        {
                            Some(role.clone())
                        }
                        _ => None,
                    })
                    .collect();
                for role in stale_screens {
                    let _ = self.primary_mut().context_stack.remove_system(&role);
                }
                for (idx, screen) in report.screens.iter().enumerate() {
                    let map = if screen.map.is_empty() {
                        "UI"
                    } else {
                        screen.map.as_str()
                    };
                    let priority = if screen.modal {
                        310 + (idx as i32) + screen.priority
                    } else {
                        90 + (idx as i32) + screen.priority
                    };
                    let blocking = if screen.modal && map == "UI" {
                        InputBlocking::All
                    } else {
                        InputBlocking::BoundControls
                    };
                    let name = if screen.name.is_empty() {
                        format!("ui.screen.{window}.{}", screen.screen_id)
                    } else {
                        screen.name.clone()
                    };
                    let _ = self.primary_mut().context_stack.upsert_system(
                        SystemContextRole::UiScreen {
                            window,
                            screen_id: screen.screen_id,
                        },
                        InputContextDescriptor {
                            name,
                            priority,
                            map: map.to_owned(),
                            blocking,
                        },
                        ContextPolicy {
                            blocks_keyboard: screen.modal,
                            owns_pointer: screen.modal,
                            cursor: None,
                            window: Some(window),
                            ..Default::default()
                        },
                    );
                }
                let effective_modal = report.modal_active
                    || report
                        .screens
                        .iter()
                        .any(|s| s.modal && !s.map.is_empty() && s.map != "UI");
                if effective_modal {
                    let _ = self.primary_mut().context_stack.upsert_system(
                        SystemContextRole::UiModal { window },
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
                        .remove_system(&SystemContextRole::UiModal { window });
                }

                if report.text_input_claimed {
                    any_ui_text_input = true;
                    let _ = self.primary_mut().context_stack.upsert_system(
                        SystemContextRole::UiTextInput { window },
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
                        .remove_system(&SystemContextRole::UiTextInput { window });
                }

                if report.focused || report.claims_all_keys || !report.claimed_keys.is_empty() {
                    let _ = self.primary_mut().context_stack.upsert_system(
                        SystemContextRole::UiFocus { window },
                        InputContextDescriptor {
                            name: format!("ui.focus.{window}"),
                            priority: 100,
                            map: "UI".to_owned(),
                            blocking: InputBlocking::BoundControls,
                        },
                        ContextPolicy {
                            blocks_keyboard: report.claims_all_keys,
                            claims_all_keys: report.claims_all_keys,
                            claimed_keys: report.claimed_keys.clone(),
                            window: Some(window),
                            ..Default::default()
                        },
                    );
                } else {
                    let _ = self
                        .primary_mut()
                        .context_stack
                        .remove_system(&SystemContextRole::UiFocus { window });
                }

                if report.owns_pointer {
                    let priority = if report.modal_active { 310 } else { 250 };
                    let cursor = report.cursor_request.as_ref().map(cursor_request_from_ui);
                    let _ = self.primary_mut().context_stack.upsert_system(
                        SystemContextRole::UiPointer { window },
                        InputContextDescriptor {
                            name: format!("ui.pointer.{window}"),
                            priority,
                            map: "__ui.pointer".to_owned(),
                            blocking: InputBlocking::None,
                        },
                        ContextPolicy {
                            owns_pointer: true,
                            cursor,
                            window: Some(window),
                            ..Default::default()
                        },
                    );
                } else {
                    let _ = self
                        .primary_mut()
                        .context_stack
                        .remove_system(&SystemContextRole::UiPointer { window });
                }
            }
            let _ = any_ui_text_input;
        }
        #[cfg(not(feature = "action-maps"))]
        {
            self.fallback_cursor_contexts.retain(|entry| {
                entry.role == FallbackCursorRole::ScriptCursor
                    || reports.iter().any(|report| report.window == entry.window)
            });
            for report in reports {
                let window = report.window;
                self.upsert_fallback_cursor(FallbackCursorRole::UiModal, 300, window, report.modal_active, None);
                let pointer_priority = if report.modal_active { 310 } else { 250 };
                let cursor = report.cursor_request.as_ref().map(cursor_request_from_ui);
                self.upsert_fallback_cursor(
                    FallbackCursorRole::UiPointer,
                    pointer_priority,
                    window,
                    report.owns_pointer,
                    cursor,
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

    /// Populates `port.frames` from `feed`, updates shared gameplay gestures,
    /// computes multi-tap click counts, and arbitrates `UI/Navigate`,
    /// `UI/Submit`, `UI/Cancel` and keyboard actions.
    pub fn sync_ui_port(&mut self, feed: Option<&WindowFramesFeed>, port: &mut UiInputPort) {
        self.enable_ui_actions();
        if !port.backend_installed {
            port.set_gesture_port(Box::new(SharedUiGesturePort::new(Arc::clone(&self.gestures))));
        }
        port.flush_forgotten_nodes();
        port.frames.clear();

        if let Some(feed) = feed {
            self.multi_tap
                .set_thresholds(feed.double_click.interval_secs, feed.double_click.slop_logical);
            for win in &feed.windows {
                self.known_cursor_windows.insert(win.window);
                if let Ok(mut rec) = self.gestures.lock() {
                    rec.recognize_gameplay(win.window, win.scale_factor, &win.pointers);
                }
            }
        }

        #[cfg(feature = "action-maps")]
        let extra_actions = self.read_ui_intent_actions();
        #[cfg(feature = "action-maps")]
        let (active_scheme, active_device_kind, prompts) = prompts::collect_prompt_snapshot(self);
        #[cfg(not(feature = "action-maps"))]
        let (active_scheme, active_device_kind, prompts): (
            Option<String>,
            acacia_ui_api::input_port::UiInputDeviceKind,
            Vec<acacia_ui_api::input_port::UiInputPromptInfo>,
        ) = (
            None,
            acacia_ui_api::input_port::UiInputDeviceKind::KeyboardMouse,
            Vec::new(),
        );
        port.set_prompts(active_scheme.clone(), active_device_kind, prompts);

        let macos = feed.map_or(cfg!(target_os = "macos"), |f| f.macos_accelerators);
        let context_menu_on_press = feed.is_none_or(|f| f.context_menu_on_press);
        let feed_windows: &[WindowFeedFrame] = feed.map_or(&[], |f| f.windows.as_slice());

        #[cfg(feature = "action-maps")]
        let target_window_for_gamepad = feed_windows.first().map(|w| w.window).unwrap_or(0);

        for win in feed_windows {
            if win.focus_lost {
                self.multi_tap.reset_window(win.window);
            }
            let (start, pointer_steps) = self.build_pointer_steps(win);
            #[cfg(feature = "action-maps")]
            let mut key_steps = self.build_key_steps_action_maps(win, macos);
            #[cfg(not(feature = "action-maps"))]
            let key_steps = self.build_key_steps_raw(win, macos);

            #[cfg(feature = "action-maps")]
            if win.window == target_window_for_gamepad {
                self.merge_extra_ui_actions(win, &mut key_steps, extra_actions);
            }

            port.frames.push(UiInputWindowFrame {
                window: win.window,
                scale_factor: win.scale_factor.max(0.0001),
                focus_lost: win.focus_lost,
                held_modifiers: modifiers_from_feed(win.current_modifiers),
                start,
                pointer_steps,
                key_steps,
                active_device_kind,
                active_scheme: active_scheme.clone(),
                context_menu_on_press,
            });
        }

        // If gamepad (or keyboard provider without WindowFramesFeed) drove UI
        // actions when no window frame existed at all, still deliver a synthetic
        // frame to UI on the primary window.
        #[cfg(feature = "action-maps")]
        if feed_windows.is_empty()
            && (extra_actions.navigation.is_some() || extra_actions.submit || extra_actions.cancel)
        {
            self.known_cursor_windows.insert(0);
            let step = UiInputKeyStep {
                pointer_sequence: usize::MAX,
                navigation: extra_actions.navigation,
                submit: extra_actions.submit,
                submit_activate: extra_actions.submit,
                submit_from_keyboard: extra_actions.submit_from_keyboard,
                submit_is_newline: extra_actions.submit_is_newline,
                cancel: extra_actions.cancel,
                ..Default::default()
            };
            let start = UiInputPointerStep::new(Vec::new());
            let pointer_steps = vec![start.clone()];
            port.frames.push(UiInputWindowFrame {
                window: 0,
                scale_factor: 1.0,
                focus_lost: false,
                held_modifiers: UiActionModifiers::EMPTY,
                start,
                pointer_steps,
                key_steps: vec![step],
                active_device_kind,
                active_scheme: active_scheme.clone(),
                context_menu_on_press,
            });
        }
    }

    fn build_pointer_steps(&mut self, win: &WindowFeedFrame) -> (UiInputPointerStep, Vec<UiInputPointerStep>) {
        let scale = win.scale_factor.max(0.0001);
        let pointers = &win.pointers;
        let time = self.time;

        let mut current: Vec<UiInputPointerFrame> = pointers
            .iter()
            .map(|p| {
                let count = if p.frame_start.buttons_mask != 0 {
                    self.multi_tap.active_count(win.window, p.id).max(1)
                } else {
                    1
                };
                feed_pointer_frame(p, p.frame_start, scale, count)
            })
            .collect();
        let start = UiInputPointerStep::new(current.clone()).at_rest();

        let mut edges: Vec<(usize, acacia_input_core::window_feed::FeedPointerTransition)> = pointers
            .iter()
            .enumerate()
            .flat_map(|(idx, p)| p.transitions.iter().copied().map(move |t| (idx, t)))
            .collect();
        edges.sort_by_key(|(_, edge)| edge.sequence);

        let mut routed = Vec::with_capacity(edges.len() + 1);
        for (idx, edge) in edges {
            let button = pointer_button_from_feed(edge.button);
            let prev_pos = current[idx].position;
            let mut frame = feed_pointer_frame(pointers[idx].clone_meta_ref(), edge.sample, scale, 1);
            frame.delta = [frame.position[0] - prev_pos[0], frame.position[1] - prev_pos[1]];
            if !edge.pressed && frame.delta != [0.0; 2] {
                let held_count = self.multi_tap.advance(crate::multi_tap::MultiTapSample {
                    window: win.window,
                    pointer: pointers[idx].id,
                    time,
                    position: frame.position,
                    down: None,
                    up: None,
                    any_held: current[idx].any_held,
                });
                current[idx] = UiInputPointerFrame {
                    position: frame.position,
                    delta: frame.delta,
                    away: frame.away,
                    ray: frame.ray,
                    click_count: held_count,
                    ..current[idx]
                };
                routed.push(UiInputPointerStep {
                    edge: Some(edge.sequence),
                    ..UiInputPointerStep::new(current.clone())
                });
                current[idx].delta = [0.0; 2];
                frame.delta = [0.0; 2];
            }
            let down_feed = (button.is_some() && edge.pressed).then_some(edge.button);
            let up_feed = (button.is_some() && !edge.pressed).then_some(edge.button);
            frame.click_count = if edge.canceled {
                self.multi_tap.cancel_pointer(win.window, pointers[idx].id);
                1
            } else {
                self.multi_tap.advance(crate::multi_tap::MultiTapSample {
                    window: win.window,
                    pointer: pointers[idx].id,
                    time,
                    position: frame.position,
                    down: down_feed,
                    up: up_feed,
                    any_held: frame.any_held,
                })
            };
            if let Some(button) = button {
                if edge.pressed {
                    frame.down = Some(button);
                } else if edge.canceled {
                    frame.cancel = Some(button);
                } else {
                    frame.up = Some(button);
                }
            }
            current[idx] = frame;
            routed.push(UiInputPointerStep {
                edge: Some(edge.sequence),
                ..UiInputPointerStep::new(current.clone())
            });
            current[idx].delta = [0.0; 2];
            current[idx].down = None;
            current[idx].up = None;
            current[idx].cancel = None;
        }

        for (frame, pointer) in current.iter_mut().zip(pointers.iter()) {
            let prev_pos = frame.position;
            let mut next = feed_pointer_frame(pointer, pointer.sample, scale, frame.click_count);
            next.delta = [next.position[0] - prev_pos[0], next.position[1] - prev_pos[1]];
            next.click_count = self.multi_tap.advance(crate::multi_tap::MultiTapSample {
                window: win.window,
                pointer: pointer.id,
                time,
                position: next.position,
                down: None,
                up: None,
                any_held: next.any_held,
            });
            *frame = next;
        }
        let mut last = UiInputPointerStep::new(current);
        if let Some(pointer) = pointers.get(last.primary) {
            last.wheels = pointer.wheels.iter().map(|w| wheel_from_feed(w, scale)).collect();
        }
        routed.push(last);
        (start, routed)
    }

    #[cfg(feature = "action-maps")]
    fn read_ui_intent_actions(&mut self) -> ExtraUiActions {
        let mut out = ExtraUiActions::default();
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

        let is_keyboard_device = |dev: Option<crate::DeviceId>| -> bool {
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
                crate::ActionValue::Vector2([x, y]) => {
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

    #[cfg(feature = "action-maps")]
    fn merge_extra_ui_actions(&self, win: &WindowFeedFrame, steps: &mut Vec<UiInputKeyStep>, extra: ExtraUiActions) {
        let has_kb_presses = win.key_presses.iter().any(|p| {
            p.control_path
                .strip_prefix("Keyboard/")
                .is_some_and(|k| !CHORD_MODIFIERS.contains(&k))
        });

        let add_nav = extra.navigation.filter(|_| !extra.nav_from_keyboard || !has_kb_presses);
        let add_submit = extra.submit && (!extra.submit_from_keyboard || !has_kb_presses);
        let add_cancel = extra.cancel && (!extra.cancel_from_keyboard || !has_kb_presses);

        if add_nav.is_none() && !add_submit && !add_cancel {
            return;
        }
        let target = steps.last_mut();
        if let Some(last) = target
            && last.navigation.is_none()
            && !last.submit
            && !last.cancel
            && last.pressed_keys.is_empty()
        {
            last.navigation = add_nav;
            if add_submit {
                last.submit = true;
                last.submit_activate = true;
                last.submit_from_keyboard = extra.submit_from_keyboard;
                last.submit_is_newline = extra.submit_is_newline;
            }
            if add_cancel {
                last.cancel = true;
            }
        } else {
            let mut step = UiInputKeyStep {
                pointer_sequence: usize::MAX,
                modifiers: modifiers_from_feed(win.keyboard_modifiers),
                composition: composition_from_feed(&win.composition),
                navigation: add_nav,
                ..Default::default()
            };
            if add_submit {
                step.submit = true;
                step.submit_activate = true;
                step.submit_from_keyboard = extra.submit_from_keyboard;
                step.submit_is_newline = extra.submit_is_newline;
            }
            if add_cancel {
                step.cancel = true;
            }
            steps.push(step);
        }
    }

    #[cfg(feature = "action-maps")]
    fn build_key_steps_action_maps(&self, win: &WindowFeedFrame, macos: bool) -> Vec<UiInputKeyStep> {
        let primary = self.users.primary();
        let state = self.users.get(primary).expect("primary user exists");
        let effective = state.scratch.effective_maps.as_ref().unwrap_or(&self.action_maps);
        let scheme = state.active_scheme.as_deref().unwrap_or("");
        let arb = crate::mapping::ui_keyboard_arbitration(effective, &state.context_stack, Some(scheme), win.window);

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

        let ctx = FrameArbitration {
            maps: effective,
            scheme,
            ui_map_active: arb.ui_map_active,
            blocks_all_keyboard: arb.blocks_all_keyboard,
            blocked_controls: &arb.blocked_controls,
            non_rebindable_text_edit: arb.non_rebindable_text_edit,
            default_non_ui_claims_enter: claims_key_on_non_ui_default("Keyboard/Enter"),
            default_non_ui_claims_space: claims_key_on_non_ui_default("Keyboard/Space"),
            default_non_ui_claims_escape: claims_key_on_non_ui_default("Keyboard/Escape"),
        };
        build_key_steps_common(win, macos, Some(ctx))
    }

    #[cfg(not(feature = "action-maps"))]
    fn build_key_steps_raw(&self, win: &WindowFeedFrame, macos: bool) -> Vec<UiInputKeyStep> {
        build_key_steps_common(win, macos)
    }
}

trait CloneMetaRef {
    fn clone_meta_ref(&self) -> &FeedPointer;
}
impl CloneMetaRef for FeedPointer {
    fn clone_meta_ref(&self) -> &FeedPointer {
        self
    }
}

fn feed_pointer_frame(
    pointer: &FeedPointer,
    sample: FeedPointerSample,
    scale: f32,
    click_count: u32,
) -> UiInputPointerFrame {
    UiInputPointerFrame {
        pointer: UiPointerId::new(pointer.id.saturating_add(1)),
        pointer_type: pointer_type_from_feed(pointer.kind),
        pressure: UiUnitScalar::new(if sample.pressure.is_finite() {
            sample.pressure.clamp(0.0, 1.0)
        } else {
            0.0
        })
        .unwrap_or(UiUnitScalar::ZERO),
        position: [sample.position[0] / scale, sample.position[1] / scale],
        delta: [0.0, 0.0],
        ray: sample.ray.map(|r| UiInputRay {
            origin: r.origin,
            direction: r.direction,
        }),
        any_held: sample.buttons_mask != 0,
        down: None,
        up: None,
        cancel: None,
        buttons: pointer_buttons_from_mask(sample.buttons_mask),
        click_count: click_count.max(1),
        away: sample.outside,
    }
}

/// Synchronizes UI context arbitration and cursor ownership into `InputResource`
/// and `CursorState` after UI input runs.
pub fn ui_context_and_cursor_sync_system(
    mut input: acacia_ecs::system::param::ResMut<InputResource>,
    mut port: Option<acacia_ecs::system::param::ResMut<UiInputPort>>,
    mut cursor: Option<acacia_ecs::system::param::ResMut<CursorState>>,
    pointer_caps: Option<acacia_ecs::system::param::Res<acacia_input_core::pointer::PointerCapabilities>>,
) {
    if let Some(caps) = pointer_caps {
        input.custom_cursor_images = caps.custom_images;
    }
    if let Some(port) = port.as_deref_mut() {
        let reports = std::mem::take(&mut port.reports);
        if !reports.is_empty() || input.ui_port_installed {
            input.apply_ui_reports(&reports);
        }
        port.flush_forgotten_nodes();
    }
    if let Some(cursor) = cursor.as_deref_mut() {
        let custom_images = input.custom_cursor_images;
        input.resolve_window_cursors(cursor, custom_images);
    }
}

/// Bare-world helper that ensures [`InputResource`] and [`UiInputPort`] exist,
/// polls input providers using `Time::delta_secs()`, and fills [`UiInputPort`]
/// from [`WindowFramesFeed`].
pub fn sync_world_ui_input_port(world: &mut acacia_ecs::World) {
    let mut input = world.remove_resource::<InputResource>().unwrap_or_default();
    let mut port = world.remove_resource::<UiInputPort>().unwrap_or_default();
    let mut added_provider = false;
    if let Some(pending) = world.get_resource_mut::<crate::provider::PendingInputProviders>() {
        for provider in pending.0.drain(..) {
            input.add_provider(provider);
            added_provider = true;
        }
    }
    input.enable_ui_actions();
    let delta = world
        .get_resource::<acacia_app::Time>()
        .map_or(1.0 / 60.0, |time| f64::from(time.delta_secs()));
    let has_manual_raw_keyboard = !added_provider
        && input.providers.devices().is_empty()
        && (!input.raw_state.keyboard.text_events_this_frame().is_empty() || !input.raw_state.keyboard.held.is_empty());
    if has_manual_raw_keyboard {
        input.time += delta;
        input.frame_delta = delta;
        input.frame += 1;
    } else if let Err(error) = input.poll_tick(delta) {
        tracing::warn!(?error, "UI port sync poll rejected malformed input");
    }
    if let Some(caps) = world.get_resource::<acacia_input_core::pointer::PointerCapabilities>() {
        input.custom_cursor_images = caps.custom_images;
    }
    {
        let feed = world.get_resource::<WindowFramesFeed>();
        input.sync_ui_port(feed.as_deref(), &mut port);
    }
    world.insert_resource(input);
    world.insert_resource(port);
}

/// Bare-world helper that applies UI context reports from [`UiInputPort`] and
/// resolves window cursor ownership into [`CursorState`].
pub fn sync_world_ui_context_and_cursor(world: &mut acacia_ecs::World) {
    let Some(mut input) = world.remove_resource::<InputResource>() else {
        return;
    };
    if let Some(caps) = world.get_resource::<acacia_input_core::pointer::PointerCapabilities>() {
        input.custom_cursor_images = caps.custom_images;
    }
    if let Some(port) = world.get_resource_mut::<UiInputPort>() {
        let reports = std::mem::take(&mut port.reports);
        if !reports.is_empty() || input.ui_port_installed {
            input.apply_ui_reports(&reports);
        }
        port.flush_forgotten_nodes();
    }
    let mut cursor = world.remove_resource::<CursorState>().unwrap_or_default();
    let custom_images = input.custom_cursor_images;
    input.resolve_window_cursors(&mut cursor, custom_images);
    world.insert_resource(cursor);
    world.insert_resource(input);
}

#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/ui_port/mod.rs"]
mod tests;
