//! Pointer and keyboard interaction over the shared select selection writer.

use super::*;
use acacia_ui_api::UISelectionMode;
use acacia_ui_mount::systems::controls::select as control;
use acacia_ui_mount::systems::popup::{self as manager, PopupOpening};

pub(super) struct SelectMenuHost<'a> {
    pub(super) menus: &'a mut acacia_window::WindowMenus,
    pub(super) context: &'a UIFrameContext,
    pub(super) runtime_viewport: Option<[f32; 4]>,
}

pub(super) fn invoke(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    modifiers: acacia_ui_api::UIActionModifiers,
    target: u32,
    select_host: Option<&mut SelectMenuHost<'_>>,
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
                acacia_ui_api::UIPopupReason::Cancel,
                modifiers,
            );
        } else {
            open(state, stream, canvas, target, modifiers, select_host);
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
    if control::mode(state.view(), select) != UISelectionMode::Multiple
        && let Some(popup) = control::popup(state.view(), select)
    {
        manager::close(
            state,
            stream,
            canvas,
            popup,
            acacia_ui_api::UIPopupReason::Submit,
            modifiers,
        );
    }
    true
}

fn open(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    select: u32,
    modifiers: acacia_ui_api::UIActionModifiers,
    select_host: Option<&mut SelectMenuHost<'_>>,
) {
    if let Some(host) = select_host
        && host.menus.native()
        && state.view().style(select).appearance == acacia_ui_style::Appearance::Auto
        && control::mode(state.view(), select) != UISelectionMode::Multiple
        && !is_within_disabled_control(state.view(), select)
        && open_native(state, select, host)
    {
        return;
    }
    let Some(popup) = control::popup(state.view(), select) else {
        return;
    };
    let mut opening = PopupOpening::authored(state, popup, acacia_ui_api::UIPopupReason::Programmatic);
    opening.anchor = acacia_ui_mount::popup::UIPopupAnchor::Element(select);
    opening.within = Some(select);
    manager::open_as(state, stream, canvas, popup, opening, modifiers);
}

fn selection_key_id(key: &acacia_ui_mount::UISelectionKey) -> String {
    match key {
        acacia_ui_mount::UISelectionKey::Text(text) => text.clone(),
        acacia_ui_mount::UISelectionKey::Integer(number) => number.to_string(),
    }
}

fn open_native(state: &mut MountedUIInstance, select: u32, host: &mut SelectMenuHost<'_>) -> bool {
    let Some(rect) = controls::absolute_layout_rect(state, select) else {
        return false;
    };
    let Some(position) = window_position_from_canvas(
        state,
        [rect.x, rect.y + rect.height],
        &host.context.window_sizes,
        host.context.authoring_preview.as_ref(),
        host.runtime_viewport,
    ) else {
        return false;
    };
    let options = control::eligible(state.view(), select);
    let entries = {
        let view = state.view();
        let selected = &state.selection_at(select).keys;
        options
            .iter()
            .map(|&option| {
                let key = control::key(view, option);
                let enabled = !view.is_disabled(option);
                let mut item =
                    acacia_window::WindowMenuItem::new(selection_key_id(&key), control::label(view, option), enabled);
                item.checked = selected.contains(&key).then_some(true);
                acacia_window::WindowMenuEntry::Item(item)
            })
            .collect()
    };
    let menu = acacia_window::WindowMenu::new("select", "", entries);
    let Some(id) = host.menus.open_context(
        state.target_window,
        [f64::from(position[0]), f64::from(position[1])],
        menu,
        false,
    ) else {
        return false;
    };
    let active = {
        let view = state.view();
        options
            .iter()
            .copied()
            .find(|&option| view.is_selected(option))
            .or_else(|| options.first().copied())
    };
    control::set_active(state, select, active);
    let target_window = state.target_window;
    let previous = state.live_node_mut(select).and_then(|mut node| {
        let interaction = node.select_mut();
        interaction.prefix.clear();
        interaction.native_menu.replace((target_window, id))
    });
    // A request this select still had up was dismissed by the one replacing
    // it, and nothing else reads that dismissal.
    if let Some((window, previous)) = previous {
        host.menus.take_context_result(window, previous);
    }
    true
}

pub(super) fn poll_native_results(world: &World) {
    let pending: Vec<(
        acacia_core::Entity,
        u32,
        acacia_window::WindowId,
        acacia_window::WindowContextMenuId,
    )> = {
        let Some(menus) = world.get_resource::<acacia_window::WindowMenus>() else {
            return;
        };
        if !menus.native() {
            return;
        }
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return;
        };
        store
            .iter()
            .flat_map(|(&entity, state)| {
                state.live_nodes().filter_map(move |node| {
                    let (window, id) = node.state().select.native_menu?;
                    Some((entity, node.index(), window, id))
                })
            })
            .collect()
    };
    if pending.is_empty() {
        return;
    }
    let resources = world.resources();
    let Some(mut menus) = resources.borrow_mut::<acacia_window::WindowMenus>() else {
        return;
    };
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue
        .as_deref_mut()
        .map(acacia_ui_mount::action_events::UIActionSink::new);
    for (entity, select, window, id) in pending {
        let Some(state) = store.get_mut(entity) else {
            continue;
        };
        let result = menus.take_context_result(window, id);
        if result.is_none() && menus.has_context(window, id) {
            continue;
        }
        let Some(mut node) = state.live_node_mut(select) else {
            continue;
        };
        node.select_mut().native_menu = None;
        control::set_active(state, select, None);
        if let Some(acacia_window::WindowContextMenuResult {
            result: Ok(Some(selected_key)),
            ..
        }) = result
        {
            let option = control::eligible(state.view(), select)
                .into_iter()
                .find(|&option| selection_key_id(&control::key(state.view(), option)) == selected_key);
            if let Some(option) = option
                && control::choose(state, select, option)
            {
                changed(
                    state,
                    stream.as_mut(),
                    entity,
                    select,
                    acacia_ui_api::UIActionModifiers::EMPTY,
                );
            }
        }
    }
}

/// A menu cursor is provisional. Arrow and type-ahead change it while open;
/// Enter commits it, and Escape or click-away cancels without changing selection.
pub(super) fn keyboard(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    keyboard: &UIInputKeyStep,
    now: f64,
    select_host: Option<&mut SelectMenuHost<'_>>,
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
    let up = state.popups.is_open(popup);
    if matches!(
        keyboard.navigation,
        Some(UIFocusDirection::Next | UIFocusDirection::Previous)
    ) && up
    {
        manager::close(
            state,
            stream,
            canvas,
            popup,
            acacia_ui_api::UIPopupReason::Cancel,
            keyboard.modifiers,
        );
        return true;
    }
    if keyboard.cancel {
        return true;
    }
    if keyboard.submit_activate {
        if up {
            let active = state
                .view()
                .live_node(select)
                .and_then(|node| node.state().select.active.as_ref());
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
                    None,
                );
            }
        } else {
            open(state, stream, canvas, select, keyboard.modifiers, select_host);
        }
        return true;
    }
    if matches!(
        keyboard.alt_navigation,
        Some(UIFocusDirection::Up | UIFocusDirection::Down)
    ) {
        if !up {
            open(state, stream, canvas, select, keyboard.modifiers, select_host);
        }
        return true;
    }
    let options = control::eligible(state.view(), select);
    if options.is_empty() {
        return true;
    }
    let active = if up {
        state
            .view()
            .live_node(select)
            .and_then(|node| node.state().select.active.as_ref())
    } else {
        state.selection_at(select).keys.first()
    };
    let at = options
        .iter()
        .position(|&option| Some(&control::key(state.view(), option)) == active);
    let mut next = if keyboard.step == Some(UIInputStepOp::Home) {
        Some(0)
    } else if keyboard.step == Some(UIInputStepOp::End) {
        Some(options.len() - 1)
    } else if keyboard.step == Some(UIInputStepOp::PageDecrement)
        || matches!(
            keyboard.navigation,
            Some(UIFocusDirection::Down | UIFocusDirection::Right)
        )
    {
        Some(at.map_or(0, |at| (at + 1).min(options.len() - 1)))
    } else if keyboard.step == Some(UIInputStepOp::PageIncrement)
        || matches!(keyboard.navigation, Some(UIFocusDirection::Up | UIFocusDirection::Left))
    {
        Some(at.map_or(options.len() - 1, |at| at.saturating_sub(1)))
    } else {
        None
    };
    let typed: String = keyboard
        .text_events
        .iter()
        .filter_map(|event| match event {
            UIInputTextEvent::Committed(text) | UIInputTextEvent::KeyText(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    if !typed.is_empty()
        && !keyboard.modifiers.contains(acacia_ui_api::UIActionModifiers::CONTROL)
        && !keyboard.modifiers.contains(acacia_ui_api::UIActionModifiers::ALT)
        && let Some(mut node) = state.live_node_mut(select)
    {
        let interaction = node.select_mut();
        if now - interaction.typed_at > 0.75 {
            interaction.prefix.clear();
        }
        interaction.typed_at = now;
        interaction.prefix.push_str(&typed.to_lowercase());
        let prefix = interaction.prefix.clone();
        let repeated = prefix.chars().all(|ch| prefix.starts_with(ch));
        let query = if repeated { typed.to_lowercase() } else { prefix };
        let start = if repeated {
            at.map_or(0, |at| at + 1)
        } else {
            at.unwrap_or(0)
        };
        let view = state.view();
        next = (0..options.len())
            .map(|offset| (start + offset) % options.len())
            .find(|&at| control::label(view, options[at]).to_lowercase().starts_with(&query));
    }
    if let Some(next) = next {
        let option = options[next];
        if !up && control::mode(state.view(), select) == UISelectionMode::Multiple {
            open(state, stream.as_deref_mut(), canvas, select, keyboard.modifiers, None);
        }
        control::set_active(state, select, Some(option));
        if up {
            let handle = state.identify(option);
            let _ = acacia_ui_mount::try_presentation_scroll_into_view(
                state,
                stream.as_deref_mut(),
                canvas,
                handle,
                acacia_ui_api::UIScrollAlignment::Nearest,
                acacia_ui_api::UIScrollAlignment::Nearest,
            );
        }
        if !up
            && control::mode(state.view(), select) == UISelectionMode::Single
            && control::choose(state, select, option)
        {
            changed(state, stream, canvas, select, keyboard.modifiers);
        }
    }
    true
}

fn changed(
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    select: u32,
    modifiers: acacia_ui_api::UIActionModifiers,
) {
    acacia_ui_mount::systems::selection_actions::publish_select(
        state,
        stream,
        canvas,
        select,
        state.selection_at(select),
        modifiers,
    );
}
