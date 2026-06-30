use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::{self, BuildCancelHandle};
use acacia_editor::service::{
    EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorRefreshHint, ScriptReloadState,
};
use acacia_editor::state::ConsoleEntry;
use slint::{ComponentHandle, SharedString};

use crate::dock;
use crate::dock::bind::DockState;
use crate::{EditorBridge, MainWindow};

use super::build_jobs::{
    spawn_platform_build_thread, BuildScriptsCompletion, PlatformBuildMessage,
};
use super::command_helpers::run_command;
use super::console::push_console_info;
use super::dock_actions::with_dock_save;
use super::project_capabilities::{
    build_target_for_project, sync_package_capabilities_for_project,
};
use super::script_build::start_build_scripts_job;
use super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};

pub(super) fn wire_build_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    dock: &Rc<RefCell<DockState>>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    build_tx: &std::sync::mpsc::Sender<BuildScriptsCompletion>,
    platform_build_tx: &std::sync::mpsc::Sender<PlatformBuildMessage>,
) {
    let bridge = window.global::<EditorBridge>();

    // File > Build...: focus/open the docked Build editor window. Reset the
    // inline error and recompute whether Build & Run is available for the current
    // target.
    bridge.on_open_build_window({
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

    // The Build window's target dropdown changed: store the index and recompute
    // whether `acacia run` (Build & Run) supports it.
    bridge.on_set_build_target({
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

    // Start a platform build (or build-and-run) for the chosen target/profile.
    // Resolves params on the UI thread (so a missing project / CLI surfaces in the
    // window), then spawns the streaming worker exactly like Build Scripts: the
    // Tasks panel shows the job, the Console streams the output, and the Tasks
    // Cancel button (the shared `on_cancel_job` handler) kills the live process.
    bridge.on_start_build({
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

            // The menu gates opening on !is_building, but guard here too so a stale
            // click never starts a second concurrent build.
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

            // Enqueue + start the job and resolve build params on the UI thread.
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
                    // Surface which CLI we resolved so a stale PATH `acacia` (e.g.
                    // an old `cargo install`ed binary used because a `cargo run`
                    // dev launch has no sibling `acacia`) is visible in the Console
                    // rather than silently driving the build. See
                    // resolve_acacia_binary.
                    host.borrow_mut()
                        .service_mut()
                        .push_console_entry(ConsoleEntry::info(
                            format!("Using acacia CLI: {}", params.acacia_bin.display()),
                            "build",
                        ));
                    // Register the cancel handle BEFORE spawning so a cancel click
                    // is never raced by a missing handle (Arc-backed, shared with
                    // the worker + the cancel handler).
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
                    // Could not start (no project / CLI missing): drop the job and
                    // keep the window open with the error so the user can fix it.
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

    bridge.on_build_scripts({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let active_build = Rc::clone(active_build);
        let build_tx = build_tx.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };

            let _ = start_build_scripts_job(&window, &host, &active_build, &build_tx);
        }
    });

    // Cancel a running background job from the Tasks panel. Both build kinds (Build
    // Scripts and a platform Build) park their handle in the same `active_build`
    // slot, so this one handler cancels either: trip its shared cancel handle
    // (which kills the live child process), flip the job to Cancelled immediately
    // (the row's cancel button disappears at once), clear the building flag, log an
    // info line, and re-sync the Jobs + Console surfaces. The worker thread will
    // later observe the kill and send a `Cancelled` completion, which the timer
    // drain treats as a no-op over the already-terminal job (see the race guard).
    bridge.on_cancel_job({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let active_build = Rc::clone(active_build);
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let job_id = EditorJobId::from_u64(id as u64);

            // Trip the cancel handle if this is the in-flight build. Taking the
            // entry out of the slot here makes a double-click a harmless no-op and
            // means the later `Cancelled` drain finds nothing to clear.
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

            // Flip the job to Cancelled now (status changes, button vanishes) and
            // clear the building flag so the toolbar/affordances settle even before
            // the worker's killed process unwinds.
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

    // Drop every terminal task (done / failed / cancelled) from the Tasks panel.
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
