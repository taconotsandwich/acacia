use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::{self, BuildCancelHandle};
use acacia_editor::service::{
    EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorRefreshHint,
};
use acacia_editor::state::ConsoleEntry;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::super::build_jobs::{spawn_platform_build_thread, PlatformBuildMessage};
use super::super::project_capabilities::build_target_for_project;
use super::super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};

pub(super) fn wire_platform_build_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    platform_build_tx: &std::sync::mpsc::Sender<PlatformBuildMessage>,
) {
    let actions = window.global::<crate::EditorActions>();

    actions.on_start_build({
        let host = Rc::clone(host);
        let project_root = Rc::clone(project_root);
        let weak = window.as_weak();
        let active_build = Rc::clone(active_build);
        let platform_build_tx = platform_build_tx.clone();
        move |run| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            if !bridge.get_can_open_build_window() {
                bridge.set_build_window_error(SharedString::from(
                    "acacia-platform-build is not enabled.",
                ));
                return;
            }

            if active_build.borrow().is_some() {
                bridge.set_build_window_error(SharedString::from("A build is already running."));
                return;
            }

            let index = bridge.get_build_target_index();
            let target = match build_target_for_project(project_root.as_ref(), index) {
                Ok(target) => *target,
                Err(err) => {
                    bridge.set_build_window_error(SharedString::from(err));
                    return;
                }
            };
            let profile = if bridge.get_build_release_mode() {
                "release"
            } else {
                "dev"
            };
            let run = run && target.run_supported;

            let (job_id, params) = {
                let mut host = host.borrow_mut();
                let service = host.service_mut();
                let label = format!(
                    "{} {} ({})",
                    if run { "Run" } else { "Build" },
                    target.label,
                    profile
                );
                let job_id =
                    service.enqueue_job(EditorJobKind::Custom("PlatformBuild".to_string()), label);
                service.start_job(job_id);
                let params = project::prepare_platform_build_params(
                    service.project_path(),
                    target.token,
                    profile,
                    run,
                );
                (job_id, params)
            };

            match params {
                Ok(params) => {
                    set_is_building_surfaces(&window, true);
                    host.borrow_mut()
                        .service_mut()
                        .push_console_entry(ConsoleEntry::info(
                            format!("Using acacia CLI: {}", params.acacia_bin.display()),
                            "build",
                        ));
                    let cancel = BuildCancelHandle::new();
                    *active_build.borrow_mut() = Some((job_id, cancel.clone()));
                    bridge.set_build_window_error(SharedString::from(""));
                    let snapshot = host.borrow().service().snapshot();
                    sync_hints_surfaces(
                        &window,
                        &snapshot,
                        &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
                    );
                    spawn_platform_build_thread(platform_build_tx.clone(), job_id, params, cancel);
                }
                Err(error) => {
                    {
                        let mut host = host.borrow_mut();
                        host.service_mut().fail_job(
                            job_id,
                            EditorCommandErrorKind::ExternalTool,
                            "Build failed to start.",
                        );
                    }
                    bridge.set_build_window_error(SharedString::from(error.to_string()));
                    let snapshot = host.borrow().service().snapshot();
                    sync_hints_surfaces(&window, &snapshot, &[EditorRefreshHint::Jobs]);
                }
            }
        }
    });
}
