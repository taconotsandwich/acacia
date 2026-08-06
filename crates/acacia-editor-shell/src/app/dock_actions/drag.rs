use slint::{ComponentHandle, SharedString};

use crate::dock;
use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
use super::{rollback_failed_float, with_dock_save, with_dock_save_result};
use crate::app::surface_sync::clear_panel_drag;
use crate::app::ActionContext;

pub(super) fn wire_panel_drag_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();

    actions.on_panel_drag_started({
        let handle = surface.handle();
        let weak = window.as_weak();
        move |panel| {
            // The tab's own `moved` handler re-reads the armed flag from the
            // bridge of the window it lives in, so arm that window first; MAIN
            // then takes the drag over because it owns the single dock state.
            handle.arm_panel_drag(&panel);
            let Some(window) = weak.upgrade() else {
                return;
            };
            let drag = window.global::<EditorBridge>();
            drag.set_panel_drag_active(true);
            drag.set_panel_drag_panel_id(panel.clone());
            drag.set_panel_drag_title(SharedString::from(dock::registry::title_for(
                panel.as_str(),
            )));
            drag.set_panel_drag_hovered_leaf(-1);
            drag.set_panel_drag_hovered_zone(-1);
        }
    });

    actions.on_panel_drag_moved({
        let context = context.clone();
        let handle = surface.handle();
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (x, y) = handle.point_to_main_window(&window, x, y);
            let bridge = window.global::<EditorBridge>();
            bridge.set_panel_drag_x(x);
            bridge.set_panel_drag_y(y);
            let panel = bridge.get_panel_drag_panel_id().to_string();
            let state = context.dock().borrow();
            let (ax, ay) = state.window_to_area(x, y);
            match state.leaf_at(ax, ay) {
                Some(leaf) => {
                    let zone = state
                        .hover_zone_for_panel(leaf, panel.as_str(), ax, ay)
                        .map(dock::projection::zone_to_int)
                        .unwrap_or(-1);
                    bridge.set_panel_drag_hovered_leaf(leaf as i32);
                    bridge.set_panel_drag_hovered_zone(zone);
                    if let Some((rx, ry, rw, rh)) = state.leaf_rect(leaf) {
                        let (ox, oy) = state.area_origin();
                        bridge.set_panel_drag_leaf_x(rx + ox);
                        bridge.set_panel_drag_leaf_y(ry + oy);
                        bridge.set_panel_drag_leaf_w(rw);
                        bridge.set_panel_drag_leaf_h(rh);
                    }
                }
                None => {
                    bridge.set_panel_drag_hovered_leaf(-1);
                    bridge.set_panel_drag_hovered_zone(-1);
                }
            }
        }
    });

    // A compositor-cancelled grab never delivers a drop, so it gets its own
    // path into the one shared reset: without this, a cancelled drag left the
    // avatar/preview overlay painted and every tab tooltip suppressed until the
    // next successful drag cleared them.
    actions.on_panel_drag_cancelled({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            clear_panel_drag(&window, context.ui().floating_windows());
        }
    });

    actions.on_panel_drag_dropped({
        let context = context.clone();
        let handle = surface.handle();
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (x, y) = handle.point_to_main_window(&window, x, y);
            let panel = window
                .global::<EditorBridge>()
                .get_panel_drag_panel_id()
                .to_string();
            let target = {
                let state = context.dock().borrow();
                let (ax, ay) = state.window_to_area(x, y);
                state.leaf_at(ax, ay).and_then(|leaf| {
                    state
                        .hover_zone_for_panel(leaf, panel.as_str(), ax, ay)
                        .map(|zone| (leaf, zone))
                })
            };
            clear_panel_drag(&window, context.ui().floating_windows());
            if panel.is_empty() {
                return;
            }
            match target {
                Some((leaf, zone)) => {
                    with_dock_save(context.dock(), &window, |state| {
                        state.drop_panel_zone(leaf, panel.as_str(), zone)
                    });
                }
                None => {
                    let did_float = with_dock_save_result(context.dock(), &window, |state| {
                        state.float_panel(panel.as_str())
                    });
                    if did_float {
                        if let Err(error) = context.ui().floating_windows().show_panel(
                            &window,
                            &context,
                            panel.as_str(),
                        ) {
                            rollback_failed_float(&window, &context, panel.as_str(), error);
                        }
                    }
                }
            }
        }
    });
}
