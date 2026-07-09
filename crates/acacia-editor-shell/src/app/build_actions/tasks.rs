use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::service::{EditorJobId, EditorRefreshHint, ScriptReloadState};
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::build_jobs::BuildScriptsCompletion;
use super::super::command_helpers::run_command;
use super::super::console::{push_console_error, push_console_info};
use super::super::script_build::start_build_scripts_job;
use super::super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};

pub(super) fn wire_build_task_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    build_tx: &std::sync::mpsc::Sender<BuildScriptsCompletion>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_build_scripts({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let active_build = Rc::clone(active_build);
        let build_tx = build_tx.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };

            let (result, job_id) =
                start_build_scripts_job(&window, &host, &active_build, &build_tx);
            // start_build_scripts_job's "already running" guard is the only path
            // that returns without enqueuing a job; every other path already
            // reports through Jobs/Console. Surface that one silent case here so
            // Build Scripts never no-ops with zero feedback (mirrors the
            // play-mode auto-build handling in play_actions/session.rs).
            if job_id.is_none() {
                push_console_error(&window, &host, result.message, "build");
            }
        }
    });

    bridge.on_cancel_job({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let active_build = Rc::clone(active_build);
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let job_id = EditorJobId::from_u64(id as u64);

            let cancelled_build = {
                let mut slot = active_build.borrow_mut();
                match slot.as_ref() {
                    Some((active_id, handle)) if *active_id == job_id => {
                        handle.cancel();
                        *slot = None;
                        true
                    }
                    _ => false,
                }
            };

            {
                let mut host = host.borrow_mut();
                let service = host.service_mut();
                service.cancel_job(job_id);
                service.set_script_reload_state(ScriptReloadState::Idle);
            }
            if cancelled_build {
                set_is_building_surfaces(&window, false);
                push_console_info(&window, &host, "Build cancelled.".to_string(), "build");
            }
            let snapshot = host.borrow().service().snapshot();
            sync_hints_surfaces(
                &window,
                &snapshot,
                &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        }
    });

    bridge.on_clear_finished_jobs({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.clear_finished_jobs());
        }
    });
}
