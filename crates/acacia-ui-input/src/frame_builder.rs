//! Builds per-window routed [`UIInputWindowFrame`] snapshots directly from
//! [`WindowFramesFeed`] and [`InputResource`].

use acacia_ecs::{Borrow, BorrowMut, Resource, World};
use acacia_input::InputResource;
use acacia_input::gesture::GestureRecognizer;
use acacia_input::multi_tap::{MultiTapSample, PointerMultiTapTracker};
use acacia_input::text_edit_keys::{is_non_rebindable_text_edit_key, is_text_edit_shortcut_letter};
use acacia_input::ui_bridge::{InputDeviceKind, UIKeyboardArbitration, UINavigateDirection, UIPolledActions};
use acacia_input_core::window_feed::{
    FeedComposition, FeedKeyModifiers, FeedKeyPress, FeedKeyTransition, FeedPointer, FeedPointerButton,
    FeedPointerKind, FeedPointerSample, FeedTextEvent, FeedWheel, FeedWheelPhase, FeedWheelUnit, WindowFeedFrame,
    WindowFramesFeed,
};
use acacia_ui_api::abi::UIUnitScalar;
use acacia_ui_api::action::UIEventPhase;
use acacia_ui_api::ids::UIPointerId;
use acacia_ui_api::input::{UIActionModifiers, UIPointerButton, UIPointerButtons, UIPointerType, UIWheelDeltaMode};
use acacia_ui_api::navigation::UIFocusDirection;

use crate::input_types::{
    UIInputClipboardIntent, UIInputComposition, UIInputHistoryStep, UIInputKeyStep, UIInputKeyTransition,
    UIInputPointerFrame, UIInputPointerStep, UIInputRay, UIInputStepOp, UIInputTextEditKeys, UIInputTextEvent,
    UIInputWheel, UIInputWheelPhase, UIInputWindowFrame,
};

const CHORD_MODIFIERS: [&str; 8] = [
    "ShiftLeft",
    "ShiftRight",
    "ControlLeft",
    "ControlRight",
    "AltLeft",
    "AltRight",
    "MetaLeft",
    "MetaRight",
];

/// Local multi-tap and gesture state used only when a world runs UI input
/// without `InputPlugin` / `InputResource`.
#[derive(Default)]
pub(crate) struct FallbackUIInputState {
    pub(crate) multi_tap: PointerMultiTapTracker,
    pub(crate) gestures: GestureRecognizer,
    pub(crate) time: f64,
}

impl Resource for FallbackUIInputState {}

/// Borrowed handle to whichever [`GestureRecognizer`] owns surface gestures
/// (`InputResource::gestures` when `InputPlugin` is present, else `FallbackUIInputState`).
pub(crate) enum GestureHost<'a> {
    Shared(Borrow<'a, InputResource>),
    Fallback(BorrowMut<'a, FallbackUIInputState>),
}

impl<'a> GestureHost<'a> {
    pub(crate) fn borrow(world: &'a World) -> Option<Self> {
        let resources = world.resources();
        if let Some(input) = resources.borrow::<InputResource>() {
            return Some(Self::Shared(input));
        }
        resources.borrow_mut::<FallbackUIInputState>().map(Self::Fallback)
    }

    pub(crate) fn with_recognizer<R>(&mut self, f: impl FnOnce(&mut GestureRecognizer) -> R) -> R {
        match self {
            Self::Shared(input) => {
                let mut rec = input.gestures.lock().expect("gesture recognizer lock");
                f(&mut rec)
            }
            Self::Fallback(fallback) => f(&mut fallback.gestures),
        }
    }
}

pub(crate) fn focus_direction_from_input(dir: UINavigateDirection) -> UIFocusDirection {
    match dir {
        UINavigateDirection::Up => UIFocusDirection::Up,
        UINavigateDirection::Down => UIFocusDirection::Down,
        UINavigateDirection::Left => UIFocusDirection::Left,
        UINavigateDirection::Right => UIFocusDirection::Right,
        UINavigateDirection::Next => UIFocusDirection::Next,
        UINavigateDirection::Previous => UIFocusDirection::Previous,
    }
}

pub(crate) fn pointer_type_from_feed(kind: FeedPointerKind) -> UIPointerType {
    match kind {
        FeedPointerKind::Mouse => UIPointerType::Mouse,
        FeedPointerKind::Touch => UIPointerType::Touch,
        FeedPointerKind::Pen => UIPointerType::Pen,
        FeedPointerKind::Ray => UIPointerType::Ray,
    }
}

pub(crate) fn pointer_kind_to_feed(kind: UIPointerType) -> FeedPointerKind {
    match kind {
        UIPointerType::Mouse => FeedPointerKind::Mouse,
        UIPointerType::Touch => FeedPointerKind::Touch,
        UIPointerType::Pen => FeedPointerKind::Pen,
        UIPointerType::Ray => FeedPointerKind::Ray,
    }
}

/// Builds per-window routed input frames directly from `WindowFramesFeed` and
/// `InputResource` (falling back to `FallbackUIInputState` when `InputResource`
/// is absent).
pub(crate) fn build_window_frames(world: &mut World) -> Vec<UIInputWindowFrame> {
    let feed = world.get_resource::<WindowFramesFeed>().map(|f| f.clone());
    if let Some(mut input) = world.remove_resource::<InputResource>() {
        let frames = build_frames_with_input(&mut input, feed.as_ref());
        world.insert_resource(input);
        return frames;
    }

    let delta = world
        .get_resource::<acacia_app::Time>()
        .map_or(0.0, |time| f64::from(time.delta_secs()));
    if world.get_resource::<FallbackUIInputState>().is_none() {
        world.insert_resource(FallbackUIInputState::default());
    }
    let mut fallback = world.remove_resource::<FallbackUIInputState>().unwrap_or_default();
    fallback.time += delta;
    let frames = build_frames_without_input(&mut fallback, feed.as_ref());
    world.insert_resource(fallback);
    frames
}

trait ClickStreak {
    fn active_count(&self, window: u64, pointer: u64) -> u32;
    fn advance(&mut self, sample: MultiTapSample) -> u32;
    fn cancel(&mut self, window: u64, pointer: u64);
}

impl ClickStreak for InputResource {
    fn active_count(&self, window: u64, pointer: u64) -> u32 {
        self.active_pointer_click_count(window, pointer)
    }

    fn advance(&mut self, sample: MultiTapSample) -> u32 {
        self.advance_pointer_click_count(sample)
    }

    fn cancel(&mut self, window: u64, pointer: u64) {
        self.cancel_pointer_click_streak(window, pointer);
    }
}

impl ClickStreak for PointerMultiTapTracker {
    fn active_count(&self, window: u64, pointer: u64) -> u32 {
        PointerMultiTapTracker::active_count(self, window, pointer)
    }

    fn advance(&mut self, sample: MultiTapSample) -> u32 {
        PointerMultiTapTracker::advance(self, sample)
    }

    fn cancel(&mut self, window: u64, pointer: u64) {
        PointerMultiTapTracker::cancel_pointer(self, window, pointer);
    }
}

pub(crate) fn build_frames_with_input(
    input: &mut InputResource,
    feed: Option<&WindowFramesFeed>,
) -> Vec<UIInputWindowFrame> {
    input.enable_ui_actions();
    if let Some(feed) = feed {
        input.set_double_click_thresholds(feed.double_click.interval_secs, feed.double_click.slop_logical);
        for win in &feed.windows {
            input.register_cursor_window(win.window);
        }
    }

    let extra_actions = input.poll_ui_intent_actions();
    let active_device_kind = input.active_device_kind();
    let macos = feed.map_or(cfg!(target_os = "macos"), |f| f.macos_accelerators);
    let feed_windows: &[WindowFeedFrame] = feed.map_or(&[], |f| f.windows.as_slice());
    let target_window_for_gamepad = feed_windows.first().map(|w| w.window).unwrap_or(0);
    let time = input.time;

    let mut frames = Vec::with_capacity(feed_windows.len());
    for win in feed_windows {
        if win.focus_lost {
            input.reset_window_click_streaks(win.window);
        }
        let (start, pointer_steps) = build_pointer_steps(win, time, input);
        let arb = input.ui_keyboard_arbitration(win.window);
        let mut key_steps = build_key_steps(win, macos, Some((input, &arb)));
        if win.window == target_window_for_gamepad {
            merge_extra_ui_actions(win, &mut key_steps, extra_actions);
        }
        frames.push(UIInputWindowFrame {
            window: win.window,
            focus_lost: win.focus_lost,
            start,
            pointer_steps,
            key_steps,
            active_device_kind,
        });
    }

    if feed_windows.is_empty() && (extra_actions.navigation.is_some() || extra_actions.submit || extra_actions.cancel) {
        input.register_cursor_window(0);
        let step = UIInputKeyStep {
            pointer_sequence: usize::MAX,
            navigation: extra_actions.navigation.map(focus_direction_from_input),
            submit: extra_actions.submit,
            submit_activate: extra_actions.submit,
            submit_from_keyboard: extra_actions.submit_from_keyboard,
            submit_is_newline: extra_actions.submit_is_newline,
            cancel: extra_actions.cancel,
            ..Default::default()
        };
        let start = UIInputPointerStep::new(Vec::new());
        let pointer_steps = vec![start.clone()];
        frames.push(UIInputWindowFrame {
            window: 0,
            focus_lost: false,
            start,
            pointer_steps,
            key_steps: vec![step],
            active_device_kind,
        });
    }

    frames
}

fn build_frames_without_input(
    fallback: &mut FallbackUIInputState,
    feed: Option<&WindowFramesFeed>,
) -> Vec<UIInputWindowFrame> {
    let Some(feed) = feed else {
        return Vec::new();
    };
    fallback
        .multi_tap
        .set_thresholds(feed.double_click.interval_secs, feed.double_click.slop_logical);
    let macos = feed.macos_accelerators;
    let time = fallback.time;

    let mut frames = Vec::with_capacity(feed.windows.len());
    for win in &feed.windows {
        if win.focus_lost {
            fallback.multi_tap.reset_window(win.window);
        }
        let (start, pointer_steps) = build_pointer_steps(win, time, &mut fallback.multi_tap);
        let key_steps = build_key_steps(win, macos, None);
        frames.push(UIInputWindowFrame {
            window: win.window,
            focus_lost: win.focus_lost,
            start,
            pointer_steps,
            key_steps,
            active_device_kind: InputDeviceKind::KeyboardMouse,
        });
    }
    frames
}

fn build_pointer_steps(
    win: &WindowFeedFrame,
    time: f64,
    streak: &mut impl ClickStreak,
) -> (UIInputPointerStep, Vec<UIInputPointerStep>) {
    let scale = win.scale_factor.max(0.0001);
    let pointers = &win.pointers;

    let mut current: Vec<UIInputPointerFrame> = pointers
        .iter()
        .map(|p| {
            let count = if p.frame_start.buttons_mask != 0 {
                streak.active_count(win.window, p.id).max(1)
            } else {
                1
            };
            feed_pointer_frame(p, p.frame_start, scale, count)
        })
        .collect();
    let start = UIInputPointerStep::new(current.clone()).at_rest();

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
        let mut frame = feed_pointer_frame(&pointers[idx], edge.sample, scale, 1);
        frame.delta = [frame.position[0] - prev_pos[0], frame.position[1] - prev_pos[1]];
        if !edge.pressed && frame.delta != [0.0; 2] {
            let held_count = streak.advance(MultiTapSample {
                window: win.window,
                pointer: pointers[idx].id,
                time,
                position: frame.position,
                down: None,
                up: None,
                any_held: current[idx].any_held,
            });
            current[idx] = UIInputPointerFrame {
                position: frame.position,
                delta: frame.delta,
                away: frame.away,
                ray: frame.ray,
                click_count: held_count,
                ..current[idx]
            };
            routed.push(UIInputPointerStep {
                edge: Some(edge.sequence),
                ..UIInputPointerStep::new(current.clone())
            });
            current[idx].delta = [0.0; 2];
            frame.delta = [0.0; 2];
        }
        let down_feed = (button.is_some() && edge.pressed).then_some(edge.button);
        let up_feed = (button.is_some() && !edge.pressed).then_some(edge.button);
        frame.click_count = if edge.canceled {
            streak.cancel(win.window, pointers[idx].id);
            1
        } else {
            streak.advance(MultiTapSample {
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
        routed.push(UIInputPointerStep {
            edge: Some(edge.sequence),
            ..UIInputPointerStep::new(current.clone())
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
        next.click_count = streak.advance(MultiTapSample {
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
    let mut last = UIInputPointerStep::new(current);
    if let Some(pointer) = pointers.get(last.primary) {
        last.wheels = pointer.wheels.iter().map(|w| wheel_from_feed(w, scale)).collect();
    }
    routed.push(last);
    (start, routed)
}

fn pointer_button_from_feed(button: FeedPointerButton) -> Option<UIPointerButton> {
    match button {
        FeedPointerButton::Left => Some(UIPointerButton::Primary),
        FeedPointerButton::Right => Some(UIPointerButton::Secondary),
        FeedPointerButton::Middle => Some(UIPointerButton::Auxiliary),
        FeedPointerButton::Back => Some(UIPointerButton::Back),
        FeedPointerButton::Forward => Some(UIPointerButton::Forward),
        FeedPointerButton::None | FeedPointerButton::Other => None,
    }
}

fn pointer_buttons_from_mask(mask: u8) -> UIPointerButtons {
    let mut out = UIPointerButtons::EMPTY;
    if mask & 0x01 != 0 {
        out = out.with(UIPointerButtons::PRIMARY);
    }
    if mask & 0x02 != 0 {
        out = out.with(UIPointerButtons::SECONDARY);
    }
    if mask & 0x04 != 0 {
        out = out.with(UIPointerButtons::AUXILIARY);
    }
    if mask & 0x08 != 0 {
        out = out.with(UIPointerButtons::BACK);
    }
    if mask & 0x10 != 0 {
        out = out.with(UIPointerButtons::FORWARD);
    }
    out
}

fn wheel_from_feed(wheel: &FeedWheel, scale: f32) -> UIInputWheel {
    UIInputWheel {
        phase: match wheel.phase {
            FeedWheelPhase::Started => UIInputWheelPhase::Started,
            FeedWheelPhase::Moved => UIInputWheelPhase::Moved,
            FeedWheelPhase::Ended => UIInputWheelPhase::Ended,
            FeedWheelPhase::Cancelled => UIInputWheelPhase::Cancelled,
        },
        travel: wheel.travel(scale),
        raw_delta: match wheel.unit {
            FeedWheelUnit::Lines => wheel.delta,
            FeedWheelUnit::Pixels => wheel.travel(scale),
        },
        delta_mode: match wheel.unit {
            FeedWheelUnit::Lines => UIWheelDeltaMode::Line,
            FeedWheelUnit::Pixels => UIWheelDeltaMode::Pixel,
        },
    }
}

fn feed_pointer_frame(
    pointer: &FeedPointer,
    sample: FeedPointerSample,
    scale: f32,
    click_count: u32,
) -> UIInputPointerFrame {
    UIInputPointerFrame {
        pointer: UIPointerId::new(pointer.id.saturating_add(1)),
        pointer_type: pointer_type_from_feed(pointer.kind),
        pressure: UIUnitScalar::new(if sample.pressure.is_finite() {
            sample.pressure.clamp(0.0, 1.0)
        } else {
            0.0
        })
        .unwrap_or(UIUnitScalar::ZERO),
        position: [sample.position[0] / scale, sample.position[1] / scale],
        delta: [0.0, 0.0],
        ray: sample.ray.map(|r| UIInputRay {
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

fn modifiers_from_feed(mods: FeedKeyModifiers) -> UIActionModifiers {
    let mut out = UIActionModifiers::EMPTY;
    if mods.shift {
        out = out.with(UIActionModifiers::SHIFT);
    }
    if mods.control {
        out = out.with(UIActionModifiers::CONTROL);
    }
    if mods.alt {
        out = out.with(UIActionModifiers::ALT);
    }
    if mods.meta {
        out = out.with(UIActionModifiers::META);
    }
    out
}

fn text_event_from_feed(event: &FeedTextEvent) -> UIInputTextEvent {
    match event {
        FeedTextEvent::CompositionStarted => UIInputTextEvent::CompositionStarted,
        FeedTextEvent::CompositionUpdated { text, selection } => UIInputTextEvent::CompositionUpdated {
            text: text.clone(),
            selection: *selection,
        },
        FeedTextEvent::Committed(text) => UIInputTextEvent::Committed(text.clone()),
        FeedTextEvent::KeyText(text) => UIInputTextEvent::KeyText(text.clone()),
        FeedTextEvent::CompositionEnded => UIInputTextEvent::CompositionEnded,
    }
}

fn composition_from_feed(comp: &FeedComposition) -> UIInputComposition {
    UIInputComposition {
        active: comp.active,
        preedit: comp.preedit.clone(),
        selection: comp.selection,
    }
}

pub(crate) fn build_key_steps(
    win: &WindowFeedFrame,
    macos: bool,
    input_arb: Option<(&InputResource, &UIKeyboardArbitration)>,
) -> Vec<UIInputKeyStep> {
    let text = &win.text_events;
    let marks = &win.text_pointer_sequences;
    let mut steps = Vec::new();
    let mut taken = 0usize;

    for key in ordered_keys(win) {
        let (press, control, modifiers, mark, text_before, phase) = match key {
            OrderedKey::Press(press) => (
                Some(press),
                &press.control_path,
                press.modifiers,
                press.pointer_sequence,
                press.text_before,
                UIEventPhase::Start,
            ),
            OrderedKey::Release(edge) => (
                None,
                &edge.control_path,
                edge.modifiers,
                edge.pointer_sequence,
                edge.text_before,
                if edge.focus_lost_cancel {
                    UIEventPhase::Cancel
                } else {
                    UIEventPhase::End
                },
            ),
        };
        let Some(key) = control.strip_prefix("Keyboard/") else {
            continue;
        };
        if CHORD_MODIFIERS.contains(&key) {
            continue;
        }
        let arrived = text_before.clamp(taken, text.len());
        let own = if press.is_some() {
            taken + marks[taken..arrived].partition_point(|&seq| seq < mark)
        } else {
            arrived
        };
        push_text_steps(win, taken..own, macos, &mut steps, input_arb);
        let mut step = build_single_key_step(
            win,
            press.map(|press| (press, key)),
            &text[own..arrived],
            modifiers,
            mark,
            macos,
            input_arb,
        );
        let blocked = phase != UIEventPhase::Cancel
            && input_arb.is_some_and(|(_, arb)| arb.blocks_all_keyboard || arb.blocked_controls.contains(control));
        if !blocked {
            step.key_event = Some(UIInputKeyTransition {
                key: key.to_owned(),
                phase,
                modifiers: modifiers_from_feed(modifiers),
            });
        }
        steps.push(step);
        taken = arrived;
    }

    push_text_steps(win, taken..text.len(), macos, &mut steps, input_arb);

    if steps.is_empty() {
        steps.push(build_single_key_step(
            win,
            None,
            &[],
            win.keyboard_modifiers,
            usize::MAX,
            macos,
            input_arb,
        ));
    }

    steps
}

fn push_text_steps(
    win: &WindowFeedFrame,
    range: std::ops::Range<usize>,
    macos: bool,
    steps: &mut Vec<UIInputKeyStep>,
    input_arb: Option<(&InputResource, &UIKeyboardArbitration)>,
) {
    if input_arb.is_some_and(|(_, arb)| arb.blocks_all_keyboard) {
        return;
    }
    let text = &win.text_events[range.clone()];
    let marks = &win.text_pointer_sequences[range];
    let mut start = 0;
    for run in marks.chunk_by(|a, b| a == b) {
        let end = start + run.len();
        steps.push(build_single_key_step(
            win,
            None,
            &text[start..end],
            win.keyboard_modifiers,
            run[0],
            macos,
            input_arb,
        ));
        start = end;
    }
}

fn build_single_key_step(
    win: &WindowFeedFrame,
    press: Option<(&FeedKeyPress, &str)>,
    text: &[FeedTextEvent],
    facts: FeedKeyModifiers,
    pointer_sequence: usize,
    macos: bool,
    input_arb: Option<(&InputResource, &UIKeyboardArbitration)>,
) -> UIInputKeyStep {
    let key = press.map(|(_, k)| k);
    let control_path = press.map(|(p, _)| p.control_path.as_str()).unwrap_or("");
    let primary_mod = if macos { facts.meta } else { facts.control };
    let word = if macos { facts.alt } else { facts.control };

    let blocked_by_higher_context = input_arb.is_some_and(|(_, arb)| {
        arb.blocks_all_keyboard || (!control_path.is_empty() && arb.blocked_controls.contains(control_path))
    });

    let keep_non_rebindable = input_arb.is_some_and(|(_, arb)| {
        arb.non_rebindable_text_edit
            && !arb.blocks_all_keyboard
            && is_non_rebindable_text_edit_key(control_path, facts.control || facts.meta)
    });

    let edit_down = |name: &str| (!blocked_by_higher_context || keep_non_rebindable) && key == Some(name);
    let accelerated_edit =
        |name: &str| (!blocked_by_higher_context || keep_non_rebindable) && primary_mod && key == Some(name);

    let is_protected_shortcut = keep_non_rebindable
        && (is_text_edit_shortcut_letter(control_path) && (facts.control || facts.meta)
            || matches!(key, Some("Backspace" | "Delete" | "Home" | "End")));

    let text_blocked = input_arb.is_some_and(|(_, arb)| arb.blocks_all_keyboard);

    let (submit, submit_activate, submit_is_newline, cancel, navigation) =
        if blocked_by_higher_context || is_protected_shortcut {
            (false, false, false, false, None)
        } else if let Some(key_name) = key {
            match input_arb {
                Some((input, arb)) => {
                    let resolved = input.resolve_ui_keyboard_actions(arb, key_name, control_path, facts.shift);
                    (
                        resolved.submit,
                        resolved.submit_activate,
                        resolved.submit_is_newline,
                        resolved.cancel,
                        resolved.navigation.map(focus_direction_from_input),
                    )
                }
                None => {
                    let submit = matches!(key_name, "Enter" | "NumpadEnter");
                    (
                        submit,
                        submit || key_name == "Space",
                        submit,
                        key_name == "Escape",
                        raw_navigation(key_name, facts.shift),
                    )
                }
            }
        } else {
            (false, false, false, false, None)
        };

    let alt_navigation = if blocked_by_higher_context || !facts.alt {
        None
    } else {
        match key {
            Some("ArrowUp") => Some(UIFocusDirection::Up),
            Some("ArrowDown") => Some(UIFocusDirection::Down),
            Some("ArrowLeft") => Some(UIFocusDirection::Left),
            Some("ArrowRight") => Some(UIFocusDirection::Right),
            _ => None,
        }
    };

    let step = if blocked_by_higher_context {
        None
    } else {
        match key {
            Some("ArrowUp" | "ArrowRight") => Some(UIInputStepOp::Increment),
            Some("ArrowDown" | "ArrowLeft") => Some(UIInputStepOp::Decrement),
            Some("PageUp") => Some(UIInputStepOp::PageIncrement),
            Some("PageDown") => Some(UIInputStepOp::PageDecrement),
            Some("Home") => Some(UIInputStepOp::Home),
            Some("End") => Some(UIInputStepOp::End),
            _ => None,
        }
    };

    UIInputKeyStep {
        pointer_sequence,
        modifiers: modifiers_from_feed(facts),
        select_all: accelerated_edit("KeyA"),
        text_events: if text_blocked {
            Vec::new()
        } else {
            text.iter().map(text_event_from_feed).collect()
        },
        composition: if text_blocked {
            UIInputComposition::default()
        } else {
            composition_from_feed(&win.composition)
        },
        edit_keys: UIInputTextEditKeys {
            backspace: edit_down("Backspace") || edit_down("NumpadBackspace"),
            delete: edit_down("Delete"),
            left: edit_down("ArrowLeft"),
            right: edit_down("ArrowRight"),
            up: edit_down("ArrowUp"),
            down: edit_down("ArrowDown"),
            home: edit_down("Home"),
            end: edit_down("End"),
            extend: facts.shift,
            word,
        },
        clipboard: if accelerated_edit("KeyC") {
            Some(UIInputClipboardIntent::Copy)
        } else if accelerated_edit("KeyX") {
            Some(UIInputClipboardIntent::Cut)
        } else if accelerated_edit("KeyV") {
            Some(UIInputClipboardIntent::Paste)
        } else {
            None
        },
        history: if accelerated_edit("KeyY") {
            Some(UIInputHistoryStep::Forward)
        } else if accelerated_edit("KeyZ") {
            Some(if facts.shift {
                UIInputHistoryStep::Forward
            } else {
                UIInputHistoryStep::Back
            })
        } else {
            None
        },
        step,
        navigation,
        alt_navigation,
        submit,
        submit_activate,
        submit_from_keyboard: submit,
        submit_is_newline,
        cancel,
        key_event: None,
        context_menu: !blocked_by_higher_context && asks_for_context_menu(key, facts),
    }
}

fn merge_extra_ui_actions(win: &WindowFeedFrame, steps: &mut Vec<UIInputKeyStep>, extra: UIPolledActions) {
    let has_kb_presses = win.key_presses.iter().any(|p| {
        p.control_path
            .strip_prefix("Keyboard/")
            .is_some_and(|k| !CHORD_MODIFIERS.contains(&k))
    });

    let add_nav = extra
        .navigation
        .filter(|_| !extra.nav_from_keyboard || !has_kb_presses)
        .map(focus_direction_from_input);
    let add_submit = extra.submit && (!extra.submit_from_keyboard || !has_kb_presses);
    let add_cancel = extra.cancel && (!extra.cancel_from_keyboard || !has_kb_presses);

    if add_nav.is_none() && !add_submit && !add_cancel {
        return;
    }
    if let Some(last) = steps.last_mut()
        && last.navigation.is_none()
        && !last.submit
        && !last.cancel
        && last.key_event.is_none()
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
        let mut step = UIInputKeyStep {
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

fn asks_for_context_menu(key: Option<&str>, facts: FeedKeyModifiers) -> bool {
    let FeedKeyModifiers {
        control,
        shift,
        alt,
        meta,
    } = facts;
    match key {
        Some("ContextMenu") => !(control || shift || alt || meta),
        Some("F10") => shift && !(control || alt || meta),
        _ => false,
    }
}

fn raw_navigation(key: &str, shift: bool) -> Option<UIFocusDirection> {
    match key {
        "Tab" if shift => Some(UIFocusDirection::Previous),
        "Tab" => Some(UIFocusDirection::Next),
        "ArrowLeft" => Some(UIFocusDirection::Left),
        "ArrowRight" => Some(UIFocusDirection::Right),
        "ArrowUp" => Some(UIFocusDirection::Up),
        "ArrowDown" => Some(UIFocusDirection::Down),
        _ => None,
    }
}

enum OrderedKey<'a> {
    Press(&'a FeedKeyPress),
    Release(&'a FeedKeyTransition),
}

fn ordered_keys(win: &WindowFeedFrame) -> Vec<OrderedKey<'_>> {
    let mut keys: Vec<_> = win
        .key_presses
        .iter()
        .map(OrderedKey::Press)
        .chain(
            win.key_transitions
                .iter()
                .filter(|edge| !edge.pressed)
                .map(OrderedKey::Release),
        )
        .collect();
    keys.sort_by_key(|key| match key {
        OrderedKey::Press(press) => press.key_sequence,
        OrderedKey::Release(edge) => edge.key_sequence,
    });
    keys
}
