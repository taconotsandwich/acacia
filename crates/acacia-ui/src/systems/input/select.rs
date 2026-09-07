//! Pointer and keyboard interaction over the shared select selection writer.

use super::*;
use crate::systems::controls::select as control;
use crate::systems::popup::{self as manager, PopupOpening};
use acacia_ui_api::{UiActionSelection, UiCollectionKey, UiOptionI64, UiSelectionMode};

pub(super) fn invoke(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    modifiers: acacia_ui_api::UiActionModifiers,
    target: u32,
) -> bool {
    if control::is_select(state.view(), target) {
        let Some(popup) = control::popup(state.view(), target) else {
            return true;
        };
        if state.popups.is_open(popup) {
            manager::close(
                state,
                stream,
                canvas,
                popup,
                acacia_ui_api::UiPopupCloseReason::Cancel,
                modifiers,
            );
        } else {
            open(state, stream, canvas, target, modifiers);
        }
        return true;
    }
    let Some(select) = control::option_owner(state.view(), target) else {
        return false;
    };
    if control::choose(state, select, target) {
        changed(state, stream.as_deref_mut(), canvas, select, modifiers);
    }
    control::set_active(state, select, Some(target));
    if control::mode(state.view(), select) != UiSelectionMode::Multiple {
        if let Some(popup) = control::popup(state.view(), select) {
            manager::close(
                state,
                stream,
                canvas,
                popup,
                acacia_ui_api::UiPopupCloseReason::Submit,
                modifiers,
            );
        }
    }
    true
}

fn open(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    select: u32,
    modifiers: acacia_ui_api::UiActionModifiers,
) {
    let Some(popup) = control::popup(state.view(), select) else {
        return;
    };
    let mut opening =
        PopupOpening::authored(state, popup, acacia_ui_api::UiPopupOpenReason::Programmatic);
    opening.anchor = crate::popup::UiPopupAnchor::Element(select);
    opening.within = Some(select);
    manager::open_as(state, stream, canvas, popup, opening, modifiers);
}

/// A menu cursor is provisional. Arrow and type-ahead change it while open;
/// Enter commits it, and Escape or click-away cancels without changing selection.
pub(super) fn keyboard(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    keyboard: &super::frame::KeyboardFrame,
    now: f64,
) -> bool {
    let Some(select) = state
        .focused_node
        .filter(|&node| control::is_select(state.view(), node))
    else {
        return false;
    };
    if is_within_disabled_control(state.view(), select) {
        return false;
    }
    let Some(popup) = control::popup(state.view(), select) else {
        return false;
    };
    let pressed = |key: &str| {
        keyboard
            .chords
            .iter()
            .any(|chord| chord.eq_ignore_ascii_case(key))
    };
    let up = state.popups.is_open(popup);
    if pressed("Tab") && up {
        manager::close(
            state,
            stream,
            canvas,
            popup,
            acacia_ui_api::UiPopupCloseReason::Cancel,
            keyboard.modifiers,
        );
        return true;
    }
    if pressed("Escape") {
        return true;
    }
    if pressed("Enter") || pressed("Space") {
        if up {
            let active = state.nodes[select as usize].select.active.as_ref();
            let option = control::eligible(state.view(), select)
                .into_iter()
                .find(|&option| Some(&control::key(state.view(), option)) == active);
            if let Some(option) = option {
                super::publish::invoke(
                    state,
                    stream,
                    canvas,
                    state.target_window,
                    keyboard.modifiers,
                    option,
                );
            }
        } else {
            open(state, stream, canvas, select, keyboard.modifiers);
        }
        return true;
    }
    if keyboard
        .modifiers
        .contains(acacia_ui_api::UiActionModifiers::ALT)
        && (pressed("ArrowDown") || pressed("ArrowUp"))
    {
        if !up {
            open(state, stream, canvas, select, keyboard.modifiers);
        }
        return true;
    }
    let options = control::eligible(state.view(), select);
    if options.is_empty() {
        return true;
    }
    let active = if up {
        state.nodes[select as usize].select.active.as_ref()
    } else {
        state.selection_at(select).keys.first()
    };
    let at = options
        .iter()
        .position(|&option| Some(&control::key(state.view(), option)) == active);
    let mut next = if pressed("Home") {
        Some(0)
    } else if pressed("End") {
        Some(options.len() - 1)
    } else if pressed("ArrowDown") || pressed("ArrowRight") || pressed("PageDown") {
        Some(at.map_or(0, |at| (at + 1).min(options.len() - 1)))
    } else if pressed("ArrowUp") || pressed("ArrowLeft") || pressed("PageUp") {
        Some(at.map_or(options.len() - 1, |at| at.saturating_sub(1)))
    } else {
        None
    };
    let typed: String = keyboard
        .text_events
        .iter()
        .filter_map(|event| match event {
            acacia_input::raw::TextInputEvent::Commit(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    if !typed.is_empty()
        && !keyboard
            .modifiers
            .contains(acacia_ui_api::UiActionModifiers::CONTROL)
        && !keyboard
            .modifiers
            .contains(acacia_ui_api::UiActionModifiers::ALT)
    {
        let interaction = &mut state.nodes[select as usize].select;
        if now - interaction.typed_at > 0.75 {
            interaction.prefix.clear();
        }
        interaction.typed_at = now;
        interaction.prefix.push_str(&typed.to_lowercase());
        let prefix = interaction.prefix.clone();
        let repeated = prefix.chars().all(|ch| Some(ch) == prefix.chars().next());
        let query = if repeated {
            typed.to_lowercase()
        } else {
            prefix
        };
        let start = if repeated {
            at.map_or(0, |at| at + 1)
        } else {
            at.unwrap_or(0)
        };
        next = (0..options.len())
            .map(|offset| (start + offset) % options.len())
            .find(|&at| {
                control::label(state.view(), options[at])
                    .to_lowercase()
                    .starts_with(&query)
            });
    }
    if let Some(next) = next {
        let option = options[next];
        if !up && control::mode(state.view(), select) == UiSelectionMode::Multiple {
            open(
                state,
                stream.as_deref_mut(),
                canvas,
                select,
                keyboard.modifiers,
            );
        }
        control::set_active(state, select, Some(option));
        if up {
            let handle = state.identify(option);
            let _ = crate::try_presentation_scroll_into_view(
                state,
                stream.as_deref_mut(),
                canvas,
                handle,
                acacia_ui_api::UiScrollAlignment::Nearest,
                acacia_ui_api::UiScrollAlignment::Nearest,
            );
        }
        if !up
            && control::mode(state.view(), select) == UiSelectionMode::Single
            && control::choose(state, select, option)
        {
            changed(
                state,
                stream.as_deref_mut(),
                canvas,
                select,
                keyboard.modifiers,
            );
        }
    }
    true
}

fn changed(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    select: u32,
    modifiers: acacia_ui_api::UiActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    let selection = state.selection_at(select);
    let mut keys = Vec::new();
    for key in &selection.keys {
        keys.push(match key {
            crate::UiSelectionKey::Integer(value) => UiCollectionKey::integer(*value),
            crate::UiSelectionKey::Text(value) => {
                let Some(text) = stream.push_text(value) else {
                    return;
                };
                UiCollectionKey::text(text)
            }
        });
    }
    let Some(keys) = stream.push_slice(&keys) else {
        return;
    };
    push_ui_action(
        Some(stream),
        canvas,
        UiActionSource::new(state, select),
        state.target_window,
        UiActionKind::SelectionChanged,
        modifiers,
        acacia_ui_api::UiActionPayloadData::Selection(UiActionSelection {
            selected_index: selection
                .index
                .map_or_else(UiOptionI64::none, UiOptionI64::some),
            selected_keys: keys,
        }),
    );
}
