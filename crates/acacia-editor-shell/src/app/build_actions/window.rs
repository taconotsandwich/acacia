use acacia_editor::panels;
use slint::{ComponentHandle, SharedString};

use crate::{BuildContract, EditorBridge, ViewportContract};

use super::super::action_surface::ActionSurface;
use super::super::dock_actions::with_dock_save;
use super::super::project_capabilities::{
    build_target_for_project, sync_package_capabilities_for_project,
};
use super::super::ActionContext;

pub(super) fn wire_build_window_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();
    let build = surface.global::<BuildContract>();

    actions.on_open_build_window({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let viewport = window.global::<ViewportContract>();
            let build = window.global::<BuildContract>();
            sync_package_capabilities_for_project(
                &bridge,
                &viewport,
                &build,
                context.project_root().as_ref(),
            );
            if !bridge.get_can_open_build_window() {
                tracing::warn!("Build window is unavailable: acacia-platform-build is not enabled");
                return;
            }
            build.set_build_window_error(SharedString::from(""));
            build.set_build_run_supported(
                build_target_for_project(
                    context.project_root().as_ref(),
                    build.get_build_target_index(),
                )
                .map(|target| target.run_supported)
                .unwrap_or(false),
            );
            with_dock_save(context.dock(), &window, |state| {
                state.open_or_select_panel(panels::BUILD);
            });
        }
    });

    build.on_set_build_target({
        let context = context.clone();
        let weak = window.as_weak();
        move |index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let build = window.global::<BuildContract>();
            if !bridge.get_can_open_build_window() {
                build.set_build_run_supported(false);
                build.set_build_window_error(SharedString::from(
                    "acacia-platform-build is not enabled.",
                ));
                return;
            }
            match build_target_for_project(context.project_root().as_ref(), index) {
                Ok(target) => {
                    build.set_build_target_index(index);
                    build.set_build_run_supported(target.run_supported);
                    build.set_build_window_error(SharedString::from(""));
                }
                Err(err) => {
                    build.set_build_run_supported(false);
                    build.set_build_window_error(SharedString::from(err));
                }
            }
        }
    });
}
