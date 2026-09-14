use super::super::action_surface::ActionSurface;
use super::{rollback_failed_float, with_dock_save_result};
use crate::app::{surface_sync::clear_panel_drag, ActionContext};
use crate::{EditorBridge, MainWindow};
use acacia_editor::dock::controller::{PanelDrag, PanelDrop};
use slint::{ComponentHandle, SharedString};

pub(super) fn wire_panel_drag_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();
    actions.on_panel_drag_started({
        let context = context.clone();
        let source = surface.window_id();
        let weak = window.as_weak();
        move |panel| {
            context
                .dock()
                .borrow_mut()
                .begin_panel_drag(source.clone(), &panel);
            if let Some(window) = weak.upgrade() {
                publish(&window, &context);
            }
        }
    });
    actions.on_panel_drag_moved({
        let context = context.clone();
        let source = surface.window_id();
        let handle = surface.handle();
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (x, y) = handle.point_to_main_window(&window, x, y);
            context.dock().borrow_mut().move_panel_drag(&source, [x, y]);
            publish(&window, &context);
        }
    });
    actions.on_panel_drag_cancelled({
        let context = context.clone();
        let source = surface.window_id();
        let weak = window.as_weak();
        move || {
            if context.dock().borrow_mut().cancel_panel_drag(&source) {
                if let Some(window) = weak.upgrade() {
                    clear_panel_drag(&window, context.ui().floating_windows());
                }
            }
        }
    });
    actions.on_panel_drag_dropped({
        let context = context.clone();
        let source = surface.window_id();
        let handle = surface.handle();
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (x, y) = handle.point_to_main_window(&window, x, y);
            let result = with_dock_save_result(&context, &window, |dock| {
                dock.finish_panel_drag(&source, [x, y])
            });
            if context.dock().borrow().panel_drag().is_none() {
                clear_panel_drag(&window, context.ui().floating_windows());
            }
            match result {
                PanelDrop::CreateWindow(panel) => {
                    if let Err(error) = context
                        .ui()
                        .floating_windows()
                        .show_panel(&window, &context, &panel)
                    {
                        rollback_failed_float(&window, &context, &panel, error);
                    }
                }
                PanelDrop::Docked {
                    close_window: Some(panel),
                } => context.ui().floating_windows().remove_panel(&panel),
                _ => {}
            }
        }
    });
}

fn publish(window: &MainWindow, context: &ActionContext) {
    let dock = context.dock().borrow();
    let Some(drag) = dock.panel_drag() else {
        return;
    };
    let drag = drag.clone();
    let title = dock.title_for(&drag.panel);
    drop(dock);
    project_drag(&window.global::<EditorBridge>(), &drag, &title);
    context
        .ui()
        .floating_windows()
        .for_each(|floating| project_drag(&floating.global::<EditorBridge>(), &drag, &title));
}

pub(in crate::app) fn project_drag(bridge: &EditorBridge<'_>, drag: &PanelDrag, title: &str) {
    bridge.set_panel_drag_active(true);
    bridge.set_panel_drag_panel_id(SharedString::from(&drag.panel));
    bridge.set_panel_drag_title(title.into());
    bridge.set_panel_drag_x(drag.position[0]);
    bridge.set_panel_drag_y(drag.position[1]);
    bridge.set_panel_drag_hovered_leaf(drag.target.map(|(leaf, _)| leaf as i32).unwrap_or(-1));
    bridge.set_panel_drag_hovered_zone(
        drag.target
            .map(|(_, zone)| crate::dock::projection::zone_to_int(zone))
            .unwrap_or(-1),
    );
    if let Some([x, y, w, h]) = drag.target_rect {
        bridge.set_panel_drag_leaf_x(x);
        bridge.set_panel_drag_leaf_y(y);
        bridge.set_panel_drag_leaf_w(w);
        bridge.set_panel_drag_leaf_h(h);
    }
}
