use acacia_editor::dock::controller::DockWindow;
use acacia_editor_host::input_focus::InputContext;
use slint::ComponentHandle;

use super::super::{action_surface::ActionSurface, ActionContext};
use crate::{EditorActions, EditorBridge, MainWindow};

pub(super) fn wire_input(surface: ActionSurface<'_>, context: &ActionContext) {
    super::super::wheel_scroll::install_wheel_scroll_hook(surface.native_window(), {
        let context = context.clone();
        let handle = surface.handle();
        let owner = surface.window_id();
        let weak = surface.main_window().as_weak();
        move |focused| {
            handle.set_window_focused(focused);
            if !focused {
                context.services().clear_window_input(&owner);
                if let Some(window) = weak.upgrade() {
                    sync_input(&window, &context);
                }
            }
        }
    });
    let bridge = surface.global::<EditorBridge>();
    bridge.on_claim_input({
        let context = context.clone();
        let weak = surface.main_window().as_weak();
        let owner = surface.window_id();
        move |kind| {
            let kind = match kind {
                crate::InputContext::Text => InputContext::Text,
                crate::InputContext::Graph => InputContext::Graph,
                crate::InputContext::Game => InputContext::Game,
                crate::InputContext::Viewport => InputContext::Viewport,
                _ => InputContext::Control,
            };
            let claim = context.services().claim_input(owner.clone(), kind);
            if let Some(window) = weak.upgrade() {
                sync_input(&window, &context);
            }
            claim.into()
        }
    });
    bridge.on_release_input({
        let context = context.clone();
        let weak = surface.main_window().as_weak();
        let owner = surface.window_id();
        let handle = surface.handle();
        move |claim| {
            let released = context.services().release_input(&owner, &claim);
            if let Some(window) = weak.upgrade() {
                sync_input(&window, &context);
            }
            if released == Some(InputContext::Text) {
                let context = context.clone();
                let handle = handle.clone();
                slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                    if context.services().input_focus().borrow().unclaimed() {
                        handle.give_root_focus();
                    }
                });
            }
        }
    });
    bridge.on_root_focused({
        let context = context.clone();
        let weak = surface.main_window().as_weak();
        let owner = surface.window_id();
        move || {
            context.services().clear_window_input(&owner);
            if let Some(window) = weak.upgrade() {
                sync_input(&window, &context);
            }
        }
    });
    surface.global::<EditorActions>().on_focus_window_root({
        let context = context.clone();
        let weak = surface.main_window().as_weak();
        let owner = surface.window_id();
        let handle = surface.handle();
        move || {
            context.services().clear_window_input(&owner);
            if let Some(window) = weak.upgrade() {
                sync_input(&window, &context);
            }
            handle.give_root_focus();
        }
    });
}

pub(in crate::app) fn sync_input(window: &MainWindow, context: &ActionContext) {
    let hints = context.services().take_input_refresh();
    if !hints.is_empty() {
        super::super::apply_refresh(window, context, &hints);
    }
    let focus = context.services().input_focus().borrow();
    let set = |bridge: EditorBridge<'_>, owner: &DockWindow| {
        bridge.set_text_input_focused(focus.text_focused());
        bridge.set_graph_edit_context_active(focus.graph_focused(owner));
    };
    set(window.global::<EditorBridge>(), &DockWindow::Main);
    context.ui().floating_windows().for_each(|floating| {
        set(
            floating.global::<EditorBridge>(),
            &DockWindow::Floating(floating.get_panel_id().to_string()),
        );
    });
}
