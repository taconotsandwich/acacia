//! Key-step construction and keyboard arbitration helpers for [`super`].

use acacia_input_core::window_feed::{
    FeedKeyModifiers, FeedKeyPress, FeedKeyTransition, FeedTextEvent, WindowFeedFrame,
};
use acacia_ui_api::action::UiEventPhase;
use acacia_ui_api::input::UiActionModifiers;
use acacia_ui_api::input_port::{
    UiInputClipboardIntent, UiInputComposition, UiInputHistoryStep, UiInputKeyPress, UiInputKeyStep,
    UiInputKeyTransition, UiInputStepOp, UiInputTextEditKeys, UiInputTextEvent,
};
use acacia_ui_api::navigation::UiFocusDirection;

#[cfg(feature = "action-maps")]
use crate::text_edit_keys::is_non_rebindable_text_edit_key;
use crate::text_edit_keys::is_text_edit_shortcut_letter;

pub(super) const CHORD_MODIFIERS: [&str; 8] = [
    "ShiftLeft",
    "ShiftRight",
    "ControlLeft",
    "ControlRight",
    "AltLeft",
    "AltRight",
    "MetaLeft",
    "MetaRight",
];

#[cfg(feature = "action-maps")]
#[derive(Clone, Copy, Debug)]
pub(super) struct FrameArbitration<'a> {
    pub(super) maps: &'a crate::mapping::ActionMapSet,
    pub(super) scheme: &'a str,
    pub(super) ui_map_active: bool,
    pub(super) blocks_all_keyboard: bool,
    pub(super) blocked_controls: &'a crate::hash::HashSet<String>,
    pub(super) non_rebindable_text_edit: bool,
    pub(super) default_non_ui_claims_enter: bool,
    pub(super) default_non_ui_claims_space: bool,
    pub(super) default_non_ui_claims_escape: bool,
}

pub(super) fn modifiers_from_feed(mods: FeedKeyModifiers) -> UiActionModifiers {
    let mut out = UiActionModifiers::EMPTY;
    if mods.shift {
        out = out.with(UiActionModifiers::SHIFT);
    }
    if mods.control {
        out = out.with(UiActionModifiers::CONTROL);
    }
    if mods.alt {
        out = out.with(UiActionModifiers::ALT);
    }
    if mods.meta {
        out = out.with(UiActionModifiers::META);
    }
    out
}

pub(super) fn text_event_from_feed(event: &FeedTextEvent) -> UiInputTextEvent {
    match event {
        FeedTextEvent::CompositionStarted => UiInputTextEvent::CompositionStarted,
        FeedTextEvent::CompositionUpdated { text, selection } => UiInputTextEvent::CompositionUpdated {
            text: text.clone(),
            selection: *selection,
        },
        FeedTextEvent::Committed(text) => UiInputTextEvent::Committed(text.clone()),
        FeedTextEvent::KeyText(text) => UiInputTextEvent::KeyText(text.clone()),
        FeedTextEvent::CompositionEnded => UiInputTextEvent::CompositionEnded,
    }
}

pub(super) fn composition_from_feed(comp: &acacia_input_core::window_feed::FeedComposition) -> UiInputComposition {
    UiInputComposition {
        active: comp.active,
        preedit: comp.preedit.clone(),
        selection: comp.selection,
    }
}

#[cfg(feature = "action-maps")]
pub(super) fn vector2_to_direction(x: f32, y: f32, threshold: f32) -> Option<UiFocusDirection> {
    if x.abs() >= y.abs() {
        if x >= threshold {
            Some(UiFocusDirection::Right)
        } else if x <= -threshold {
            Some(UiFocusDirection::Left)
        } else {
            None
        }
    } else if y >= threshold {
        Some(UiFocusDirection::Up)
    } else if y <= -threshold {
        Some(UiFocusDirection::Down)
    } else {
        None
    }
}

#[cfg(feature = "action-maps")]
pub(super) fn binding_mentions_path(source: &crate::mapping::BindingSource, path: &str) -> bool {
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

pub(super) fn build_key_steps_common(
    win: &WindowFeedFrame,
    macos: bool,
    #[cfg(feature = "action-maps")] ctx: Option<FrameArbitration<'_>>,
) -> Vec<UiInputKeyStep> {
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
                UiEventPhase::Start,
            ),
            OrderedKey::Release(edge) => (
                None,
                &edge.control_path,
                edge.modifiers,
                edge.pointer_sequence,
                edge.text_before,
                if edge.focus_lost_cancel {
                    UiEventPhase::Cancel
                } else {
                    UiEventPhase::End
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
        push_text_steps(
            win,
            taken..own,
            macos,
            &mut steps,
            #[cfg(feature = "action-maps")]
            ctx,
        );
        let mut step = build_single_key_step(
            win,
            press.map(|press| (press, key)),
            &text[own..arrived],
            modifiers,
            mark,
            macos,
            #[cfg(feature = "action-maps")]
            ctx,
        );
        #[cfg(feature = "action-maps")]
        let blocked = phase != UiEventPhase::Cancel
            && ctx.is_some_and(|c| c.blocks_all_keyboard || c.blocked_controls.contains(control));
        #[cfg(not(feature = "action-maps"))]
        let blocked = false;
        if !blocked {
            step.key_events.push(UiInputKeyTransition {
                key: key.to_owned(),
                phase,
                modifiers: modifiers_from_feed(modifiers),
            });
        }
        steps.push(step);
        taken = arrived;
    }

    push_text_steps(
        win,
        taken..text.len(),
        macos,
        &mut steps,
        #[cfg(feature = "action-maps")]
        ctx,
    );

    if steps.is_empty() {
        steps.push(build_single_key_step(
            win,
            None,
            &[],
            win.keyboard_modifiers,
            usize::MAX,
            macos,
            #[cfg(feature = "action-maps")]
            ctx,
        ));
    }

    steps
}

fn push_text_steps(
    win: &WindowFeedFrame,
    range: std::ops::Range<usize>,
    macos: bool,
    steps: &mut Vec<UiInputKeyStep>,
    #[cfg(feature = "action-maps")] ctx: Option<FrameArbitration<'_>>,
) {
    #[cfg(feature = "action-maps")]
    if ctx.is_some_and(|c| c.blocks_all_keyboard) {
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
            #[cfg(feature = "action-maps")]
            ctx,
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
    #[cfg(feature = "action-maps")] ctx: Option<FrameArbitration<'_>>,
) -> UiInputKeyStep {
    let key = press.map(|(_, k)| k);
    let control_path = press.map(|(p, _)| p.control_path.as_str()).unwrap_or("");
    let primary_mod = if macos { facts.meta } else { facts.control };
    let word = if macos { facts.alt } else { facts.control };

    #[cfg(feature = "action-maps")]
    let blocked_by_higher_context = ctx.is_some_and(|c| {
        c.blocks_all_keyboard || (!control_path.is_empty() && c.blocked_controls.contains(control_path))
    });
    #[cfg(not(feature = "action-maps"))]
    let blocked_by_higher_context = false;

    #[cfg(feature = "action-maps")]
    let keep_non_rebindable = ctx.is_some_and(|c| {
        c.non_rebindable_text_edit
            && !c.blocks_all_keyboard
            && is_non_rebindable_text_edit_key(control_path, facts.control || facts.meta)
    });
    #[cfg(not(feature = "action-maps"))]
    let keep_non_rebindable = false;

    let edit_down = |name: &str| (!blocked_by_higher_context || keep_non_rebindable) && key == Some(name);
    let accelerated_edit =
        |name: &str| (!blocked_by_higher_context || keep_non_rebindable) && primary_mod && key == Some(name);

    let is_protected_shortcut = keep_non_rebindable
        && (is_text_edit_shortcut_letter(control_path) && (facts.control || facts.meta)
            || matches!(key, Some("Backspace" | "Delete" | "Home" | "End")));

    let text_blocked = {
        #[cfg(feature = "action-maps")]
        {
            ctx.is_some_and(|c| c.blocks_all_keyboard)
        }
        #[cfg(not(feature = "action-maps"))]
        {
            false
        }
    };

    let (submit, submit_activate, submit_is_newline, cancel, navigation) =
        if blocked_by_higher_context || is_protected_shortcut {
            (false, false, false, false, None)
        } else {
            #[cfg(feature = "action-maps")]
            {
                resolve_keyboard_ui_actions(ctx, key, control_path, facts)
            }
            #[cfg(not(feature = "action-maps"))]
            {
                let submit = matches!(key, Some("Enter" | "NumpadEnter"));
                let submit_activate = submit || key == Some("Space");
                let cancel = key == Some("Escape");
                let nav = raw_navigation(key, facts.shift);
                (submit, submit_activate, submit, cancel, nav)
            }
        };

    let alt_navigation = if blocked_by_higher_context || !facts.alt {
        None
    } else {
        match key {
            Some("ArrowUp") => Some(UiFocusDirection::Up),
            Some("ArrowDown") => Some(UiFocusDirection::Down),
            Some("ArrowLeft") => Some(UiFocusDirection::Left),
            Some("ArrowRight") => Some(UiFocusDirection::Right),
            _ => None,
        }
    };

    let step = if blocked_by_higher_context {
        None
    } else {
        match key {
            Some("ArrowUp" | "ArrowRight") => Some(UiInputStepOp::Increment),
            Some("ArrowDown" | "ArrowLeft") => Some(UiInputStepOp::Decrement),
            Some("PageUp") => Some(UiInputStepOp::PageIncrement),
            Some("PageDown") => Some(UiInputStepOp::PageDecrement),
            Some("Home") => Some(UiInputStepOp::Home),
            Some("End") => Some(UiInputStepOp::End),
            _ => None,
        }
    };

    let modifiers = modifiers_from_feed(facts);
    let pressed_keys = if blocked_by_higher_context {
        Vec::new()
    } else {
        key.map(|k| UiInputKeyPress {
            key: k.to_owned(),
            modifiers,
        })
        .into_iter()
        .collect()
    };

    UiInputKeyStep {
        pointer_sequence,
        modifiers,
        select_all: accelerated_edit("KeyA"),
        text_events: if text_blocked {
            Vec::new()
        } else {
            text.iter().map(text_event_from_feed).collect()
        },
        composition: if text_blocked {
            UiInputComposition::default()
        } else {
            composition_from_feed(&win.composition)
        },
        edit_keys: UiInputTextEditKeys {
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
            Some(UiInputClipboardIntent::Copy)
        } else if accelerated_edit("KeyX") {
            Some(UiInputClipboardIntent::Cut)
        } else if accelerated_edit("KeyV") {
            Some(UiInputClipboardIntent::Paste)
        } else {
            None
        },
        history: if accelerated_edit("KeyY") {
            Some(UiInputHistoryStep::Forward)
        } else if accelerated_edit("KeyZ") {
            Some(if facts.shift {
                UiInputHistoryStep::Forward
            } else {
                UiInputHistoryStep::Back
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
        pressed_keys,
        key_events: Vec::new(),
        context_menu: !blocked_by_higher_context && asks_for_context_menu(key, facts),
    }
}

/// The keyboard's context-menu gestures every platform shares: the
/// `ContextMenu` key alone, or `Shift+F10`.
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

#[cfg(feature = "action-maps")]
fn resolve_keyboard_ui_actions(
    ctx: Option<FrameArbitration<'_>>,
    key: Option<&str>,
    control_path: &str,
    facts: FeedKeyModifiers,
) -> (bool, bool, bool, bool, Option<UiFocusDirection>) {
    let Some(key_name) = key else {
        return (false, false, false, false, None);
    };
    let Some(ctx) = ctx else {
        let submit = matches!(key_name, "Enter" | "NumpadEnter");
        return (
            submit,
            submit || key_name == "Space",
            submit,
            key_name == "Escape",
            raw_navigation(Some(key_name), facts.shift),
        );
    };

    let submit_id = ctx.maps.action_id(crate::ui_actions::UI_SUBMIT_KEY);
    let cancel_id = ctx.maps.action_id(crate::ui_actions::UI_CANCEL_KEY);
    let nav_id = ctx.maps.action_id(crate::ui_actions::UI_NAVIGATE_KEY);

    let submit_is_newline = matches!(key_name, "Enter" | "NumpadEnter") && !ctx.default_non_ui_claims_enter;
    let submit = if ctx.ui_map_active {
        submit_id.is_some_and(|id| crate::ui_actions::matches_ui_button_path(ctx.maps, id, ctx.scheme, control_path))
    } else {
        matches!(key_name, "Enter" | "NumpadEnter") && !ctx.default_non_ui_claims_enter
    };
    let space_activate = key_name == "Space" && (!ctx.non_rebindable_text_edit) && !ctx.default_non_ui_claims_space;
    let submit_activate = submit || space_activate;

    let cancel = if ctx.ui_map_active {
        cancel_id.is_some_and(|id| crate::ui_actions::matches_ui_button_path(ctx.maps, id, ctx.scheme, control_path))
    } else {
        key_name == "Escape" && !ctx.default_non_ui_claims_escape
    };

    let navigation = if key_name == "Tab" {
        Some(if facts.shift {
            UiFocusDirection::Previous
        } else {
            UiFocusDirection::Next
        })
    } else if ctx.ui_map_active {
        nav_id.and_then(|id| crate::ui_actions::match_ui_navigate_path(ctx.maps, id, ctx.scheme, control_path))
    } else {
        raw_navigation(Some(key_name), facts.shift)
    };

    (submit, submit_activate, submit_is_newline, cancel, navigation)
}

fn raw_navigation(key: Option<&str>, shift: bool) -> Option<UiFocusDirection> {
    match key {
        Some("Tab") if shift => Some(UiFocusDirection::Previous),
        Some("Tab") => Some(UiFocusDirection::Next),
        Some("ArrowLeft") => Some(UiFocusDirection::Left),
        Some("ArrowRight") => Some(UiFocusDirection::Right),
        Some("ArrowUp") => Some(UiFocusDirection::Up),
        Some("ArrowDown") => Some(UiFocusDirection::Down),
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

#[cfg(all(test, feature = "action-maps"))]
pub(super) fn build_key_steps_raw_for_test(win: &WindowFeedFrame, macos: bool) -> Vec<UiInputKeyStep> {
    build_key_steps_common(win, macos, None)
}
