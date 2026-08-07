use acacia_editor::panels;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, ViewportContract};

use super::super::action_surface::ActionSurface;
use super::super::dock_actions::with_dock_save;
use super::super::project_capabilities::{
    build_target_for_project, sync_package_capabilities_for_project,
};
use super::super::ActionContext;

pub(super) fn wire_build_window_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();

    actions.on_open_build_window({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let viewport = window.global::<ViewportContract>();
            sync_package_capabilities_for_project(
                &bridge,
                &viewport,
                context.project_root().as_ref(),
            );
            if !bridge.get_can_open_build_window() {
                tracing::warn!("Build window is unavailable: acacia-platform-build is not enabled");
                return;
            }
            bridge.set_build_window_error(SharedString::from(""));
            bridge.set_build_run_supported(
                build_target_for_project(
                    context.project_root().as_ref(),
                    bridge.get_build_target_index(),
                )
                .map(|target| target.run_supported)
                .unwrap_or(false),
            );
            with_dock_save(context.dock(), &window, |state| {
                state.open_or_select_panel(panels::BUILD);
            });
        }
    });

    actions.on_set_build_target({
        let context = context.clone();
        let weak = window.as_weak();
        move |index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            if !bridge.get_can_open_build_window() {
                bridge.set_build_run_supported(false);
                bridge.set_build_window_error(SharedString::from(
                    "acacia-platform-build is not enabled.",
                ));
                return;
            }
            match build_target_for_project(context.project_root().as_ref(), index) {
                Ok(target) => {
                    bridge.set_build_target_index(index);
                    bridge.set_build_run_supported(target.run_supported);
                    bridge.set_build_window_error(SharedString::from(""));
                }
                Err(err) => {
                    bridge.set_build_run_supported(false);
                    bridge.set_build_window_error(SharedString::from(err));
                }
            }
        }
    });
}
