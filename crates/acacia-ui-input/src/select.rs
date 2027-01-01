//! Pointer and keyboard interaction over the shared select selection writer.

use super::*;
use acacia_ui_api::UISelectionMode;
use acacia_ui_mount::components::UIControlState;
use acacia_ui_mount::systems::controls::select as control;
use acacia_ui_mount::systems::popup::{self as manager, PopupOpening};

pub(super) struct SelectMenuHost<'a> {
    pub(super) menus: &'a mut acacia_window::WindowMenus,
    pub(super) context: &'a UIFrameContext,
    pub(super) runtime_viewport: Option<[f32; 4]>,
}

pub(super) fn invoke(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: acacia_ui_api::UIActionModifiers,
    target: Entity,
    select_host: Option<&mut SelectMenuHost<'_>>,
) -> bool {
    let select_popup = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        control::is_select(view, target).then(|| control::popup(view, target))
    };
    if let Some(popup) = select_popup {
        let Some(popup) = popup else {
            return true;
        };
        if state.popups.is_open(popup) {
            manager::close(
                world,
                state,
                stream,
                canvas,
                popup,
                acacia_ui_api::UIPopupReason::Cancel,
                modifiers,
            );
        } else {
            open(world, state, stream, canvas, target, modifiers, select_host);
        }
        return true;
    }
    let Some(select) = ({
        let views = UIWorldViews::new(world);
        control::option_owner(views.tree(state), target)
    }) else {
        return false;
    };
    if control::choose(world, state, select, target) {
        changed(world, state, stream.as_deref_mut(), canvas, select, modifiers);
    }
    control::set_active(world, state, select, Some(target));
    let close_popup = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        (control::mode(view, select) != UISelectionMode::Multiple)
            .then(|| control::popup(view, select))
            .flatten()
    };
    if let Some(popup) = close_popup {
        manager::close(
            world,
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
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    select: Entity,
    modifiers: acacia_ui_api::UIActionModifiers,
    select_host: Option<&mut SelectMenuHost<'_>>,
) {
    let (can_native, popup) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let can_native = view.style(select).appearance == acacia_ui_style::Appearance::Auto
            && control::mode(view, select) != UISelectionMode::Multiple
            && !is_within_disabled_control(view, select);
        (can_native, control::popup(view, select))
    };
    if let Some(host) = select_host
        && host.menus.native()
        && can_native
        && open_native(world, state, select, host)
    {
        return;
    }
    let Some(popup) = popup else {
        return;
    };
    let mut opening = PopupOpening::authored(world, state, popup, acacia_ui_api::UIPopupReason::Programmatic);
    opening.anchor = acacia_ui_mount::popup::UIPopupAnchor::Element(select);
    opening.within = Some(select);
    manager::open_as(world, state, stream, canvas, popup, opening, modifiers);
}

fn selection_key_id(key: &acacia_ui_mount::UISelectionKey) -> String {
    match key {
        acacia_ui_mount::UISelectionKey::Text(text) => text.clone(),
        acacia_ui_mount::UISelectionKey::Integer(number) => number.to_string(),
    }
}

fn open_native(
    world: &mut World,
    state: &mut MountedUIInstance,
    select: Entity,
    host: &mut SelectMenuHost<'_>,
) -> bool {
    let Some(rect) = controls::absolute_layout_rect(world, state, select) else {
        return false;
    };
    let Some(position) = window_position_from_canvas(
        state,
        [rect.x(), rect.y() + rect.height()],
        &host.context.window_sizes,
        host.context.authoring_preview.as_ref(),
        host.runtime_viewport,
    ) else {
        return false;
    };
    let (entries, active) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let options = control::eligible(view, select);
        let selected = &view.selection(select).keys;
        let entries = options
            .iter()
            .map(|&option| {
                let key = control::key(view, option);
                let enabled = !view.is_disabled(option);
                let mut item =
                    acacia_window::WindowMenuItem::new(selection_key_id(&key), control::label(view, option), enabled);
                item.checked = selected.contains(&key).then_some(true);
                acacia_window::WindowMenuEntry::Item(item)
            })
            .collect();
        let active = options
            .iter()
            .copied()
            .find(|&option| view.is_selected(option))
            .or_else(|| options.first().copied());
        (entries, active)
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
    control::set_active(world, state, select, active);
    let target_window = state.target_window;
    let previous = world
        .get_component_mut::<UIControlState>(select)
        .and_then(|mut control| {
            control.select.prefix.clear();
            control.select.native_menu.replace((target_window, id))
        });
    // A request this select still had up was dismissed by the one replacing
    // it, and nothing else reads that dismissal.
    if let Some((window, previous)) = previous {
        host.menus.take_context_result(window, previous);
    }
    true
}

pub(super) fn poll_native_results(world: &mut World) {
    let pending: Vec<(
        Entity,
        Entity,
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
        let views = UIWorldViews::new(world);
        store
            .iter()
            .flat_map(|(&entity, state)| {
                let view = views.tree(state);
                view.pre_order().filter_map(move |node| {
                    let (window, id) = view.control_component(node)?.select.native_menu?;
                    Some((entity, node, window, id))
                })
            })
            .collect()
    };
    if pending.is_empty() {
        return;
    }
    if !world.resources().contains::<acacia_window::WindowMenus>() || !world.resources().contains::<UIDocumentStore>() {
        return;
    }
    world.resource_scope::<acacia_window::WindowMenus, _>(|world, mut menus| {
        with_optional_resource::<acacia_events::EngineEventQueue, _>(world, |world, mut queue| {
            let mut stream = queue.as_deref_mut().map(UIActionSink::new);
            for (entity, select, window, id) in pending {
                UIDocumentStore::with_instance_mut(world, entity, |world, state| {
                    let result = menus.take_context_result(window, id);
                    if result.is_none() && menus.has_context(window, id) {
                        return;
                    }
                    let Some(mut control) = world.get_component_mut::<UIControlState>(select) else {
                        return;
                    };
                    control.select.native_menu = None;
                    control::set_active(world, state, select, None);
                    if let Some(acacia_window::WindowContextMenuResult {
                        result: Ok(Some(selected_key)),
                        ..
                    }) = result
                    {
                        let option = {
                            let views = UIWorldViews::new(world);
                            let view = views.tree(state);
                            control::eligible(view, select)
                                .into_iter()
                                .find(|&option| selection_key_id(&control::key(view, option)) == selected_key)
                        };
                        if let Some(option) = option
                            && control::choose(world, state, select, option)
                        {
                            changed(
                                world,
                                state,
                                stream.as_mut(),
                                entity,
                                select,
                                acacia_ui_api::UIActionModifiers::EMPTY,
                            );
                        }
                    }
                });
            }
        });
    });
}

/// A menu cursor is provisional. Arrow and type-ahead change it while open;
/// Enter commits it, and Escape or click-away cancels without changing selection.
pub(super) fn keyboard(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    keyboard: &UIInputKeyStep,
    now: f64,
    select_host: Option<&mut SelectMenuHost<'_>>,
) -> bool {
    let Some((select, popup)) = ({
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        state
            .focused_node
            .filter(|&node| control::is_select(view, node) && !is_within_disabled_control(view, node))
            .and_then(|select| Some((select, control::popup(view, select)?)))
    }) else {
        return false;
    };
    let up = state.popups.is_open(popup);
    if matches!(
        keyboard.navigation,
        Some(UIFocusDirection::Next | UIFocusDirection::Previous)
    ) && up
    {
        manager::close(
            world,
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
            let option = {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                let active = view.control_component(select).and_then(|c| c.select.active.as_ref());
                control::eligible(view, select)
                    .into_iter()
                    .find(|&option| Some(&control::key(view, option)) == active)
            };
            if let Some(option) = option {
                super::publish::invoke(
                    world,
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
            open(world, state, stream, canvas, select, keyboard.modifiers, select_host);
        }
        return true;
    }
    if matches!(
        keyboard.alt_navigation,
        Some(UIFocusDirection::Up | UIFocusDirection::Down)
    ) {
        if !up {
            open(world, state, stream, canvas, select, keyboard.modifiers, select_host);
        }
        return true;
    }
    let (options, at) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let options = control::eligible(view, select);
        let active = if up {
            view.control_component(select).and_then(|c| c.select.active.as_ref())
        } else {
            view.selection(select).keys.first()
        };
        let at = options
            .iter()
            .position(|&option| Some(&control::key(view, option)) == active);
        (options, at)
    };
    if options.is_empty() {
        return true;
    }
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
        && let Some((query, repeated)) = world.get_component_mut::<UIControlState>(select).map(|mut control| {
            let interaction = &mut control.select;
            if now - interaction.typed_at > 0.75 {
                interaction.prefix.clear();
            }
            interaction.typed_at = now;
            interaction.prefix.push_str(&typed.to_lowercase());
            let prefix = interaction.prefix.clone();
            let repeated = prefix.chars().all(|ch| prefix.starts_with(ch));
            let query = if repeated { typed.to_lowercase() } else { prefix };
            (query, repeated)
        })
    {
        let start = if repeated {
            at.map_or(0, |at| at + 1)
        } else {
            at.unwrap_or(0)
        };
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        next = (0..options.len())
            .map(|offset| (start + offset) % options.len())
            .find(|&at| control::label(view, options[at]).to_lowercase().starts_with(&query));
    }
    if let Some(next) = next {
        let option = options[next];
        let mode = {
            let views = UIWorldViews::new(world);
            control::mode(views.tree(state), select)
        };
        if !up && mode == UISelectionMode::Multiple {
            open(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                select,
                keyboard.modifiers,
                None,
            );
        }
        control::set_active(world, state, select, Some(option));
        if up {
            let _ = acacia_ui_mount::try_presentation_scroll_into_view(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                option,
                acacia_ui_api::UIScrollAlignment::Nearest,
                acacia_ui_api::UIScrollAlignment::Nearest,
            );
        }
        if !up && mode == UISelectionMode::Single && control::choose(world, state, select, option) {
            changed(world, state, stream, canvas, select, keyboard.modifiers);
        }
    }
    true
}

fn changed(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    select: Entity,
    modifiers: acacia_ui_api::UIActionModifiers,
) {
    let selection = state.selection_at(world, select);
    acacia_ui_mount::systems::selection_actions::publish_select(
        world, state, stream, canvas, select, &selection, modifiers,
    );
}
