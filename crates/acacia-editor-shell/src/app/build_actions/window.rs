use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use slint::{ComponentHandle, SharedString};

use crate::dock;
use crate::dock::bind::DockState;
use crate::{EditorBridge, MainWindow};

use super::super::dock_actions::with_dock_save;
use super::super::project_capabilities::{
    build_target_for_project, sync_package_capabilities_for_project,
};

pub(super) fn wire_build_window_actions(
    window: &MainWindow,
    project_root: &Rc<PathBuf>,
    dock: &Rc<RefCell<DockState>>,
) {
    let actions = window.global::<crate::EditorActions>();

    actions.on_open_build_window({
        let dock = Rc::clone(dock);
        let project_root = Rc::clone(project_root);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            sync_package_capabilities_for_project(&bridge, project_root.as_ref());
            if !bridge.get_can_open_build_window() {
                tracing::warn!("Build window is unavailable: acacia-platform-build is not enabled");
                return;
            }
            bridge.set_build_window_error(SharedString::from(""));
            bridge.set_build_run_supported(
                build_target_for_project(project_root.as_ref(), bridge.get_build_target_index())
                    .map(|target| target.run_supported)
                    .unwrap_or(false),
            );
            with_dock_save(&dock, &window, |state| {
                state.open_or_select_panel(dock::registry::BUILD);
            });
        }
    });

    actions.on_set_build_target({
        let project_root = Rc::clone(project_root);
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
            match build_target_for_project(project_root.as_ref(), index) {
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
