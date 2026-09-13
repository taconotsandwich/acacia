//! The Build Plugins job: compiling the project's native Rust plugin crates so
//! play mode can load them.
//!
//! It is the twin of the Build Scripts job next door and shares its whole shape -
//! one exclusive build lease, a cancellable worker thread, a completion drained on
//! the UI tick, and an optional deferred play. What it adds is chaining: a project
//! that authors both halves needs its plugins and its scripts built before the
//! same enter, so a native build can carry a follow-up script build and hand the
//! deferred play on to it rather than entering play half-built.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_editor::project::BuildCancelHandle;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorJobKind, EditorJobStatus, EditorRefreshHint,
    EditorSession,
};
use acacia_editor::state::ConsoleEntry;

use crate::thumbnails::ThumbnailCache;
use crate::MainWindow;

use super::super::super::console::push_console_error;
use super::super::super::floating_windows::FloatingWindows;
use super::super::super::surface_sync::set_is_building_surfaces;
use super::super::ScriptBuildStart;
use super::workers::{spawn_native_plugin_build_thread, NativePluginBuildCompletion};
use super::{job_status, sync_hints, sync_jobs, ActiveBuild, BuildKind, BuildTick, BuildWork};

impl BuildWork {
    /// Start the Build Plugins job.
    ///
    /// `defer_play` holds the play enter until the work finishes, exactly as the
    /// script build does. `follow_up_script_build` chains a Build Scripts job onto
    /// a successful plugin build and passes the deferred play to it, which is what
    /// a project authoring both C# and Rust needs from one press of Rebuild.
    pub(in crate::app::background_work) fn start_native_plugin_build(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
        defer_play: bool,
        follow_up_script_build: bool,
    ) -> ScriptBuildStart {
        if self.active.is_some() {
            return ScriptBuildStart {
                result: EditorCommandResult::failed(
                    "A build is already running.",
                    "build",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Jobs],
                ),
                job_id: None,
                worker_started: false,
            };
        }

        let (job_id, project_dir) = {
            let mut session = session.borrow_mut();
            let job_id = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Build Plugins");
            session.start_job(job_id);
            let project_dir = PathBuf::from(session.project_path());
            (job_id, project_dir)
        };

        let cancel = BuildCancelHandle::new();
        let worker = spawn_native_plugin_build_thread(
            self.native_plugin_tx.clone(),
            job_id,
            project_dir,
            cancel.clone(),
        );
        self.active = Some(ActiveBuild {
            job_id,
            kind: BuildKind::NativePlugins,
            cancel,
            worker: Some(worker),
        });
        self.deferred_play = defer_play.then_some(job_id);
        self.follow_up_script_build = follow_up_script_build.then_some(job_id);
        set_is_building_surfaces(window, floating_windows, true);
        sync_jobs(window, session, floating_windows, thumbnails);
        ScriptBuildStart {
            result: EditorCommandResult::succeeded(
                "Build Plugins started.",
                "build",
                vec![EditorRefreshHint::Jobs],
            ),
            job_id: Some(job_id),
            worker_started: true,
        }
    }

    pub(super) fn drain_native_plugin_completions(&mut self, tick: &BuildTick<'_>) {
        while let Ok(completion) = self.native_plugin_rx.try_recv() {
            let job_id = match &completion {
                NativePluginBuildCompletion::Success { job_id, .. }
                | NativePluginBuildCompletion::Failure { job_id, .. }
                | NativePluginBuildCompletion::Cancelled { job_id } => *job_id,
            };
            if !self.owns(job_id, BuildKind::NativePlugins) {
                continue;
            }
            let cancelled = job_status(tick.session, job_id) == Some(EditorJobStatus::Cancelled);
            let mut succeeded = false;
            let mut built_project: Option<PathBuf> = None;
            match completion {
                NativePluginBuildCompletion::Cancelled { .. } => {
                    if !cancelled {
                        tick.session.borrow_mut().cancel_job(job_id);
                    }
                }
                _ if cancelled => {}
                NativePluginBuildCompletion::Success { plugins, .. } => {
                    succeeded = true;
                    let mut session = tick.session.borrow_mut();
                    session.push_console_entry(ConsoleEntry::info(
                        format!("Build Plugins succeeded: {plugins} plugin(s) compiled."),
                        "build",
                    ));
                    session.complete_job(job_id, "Build Plugins complete.");
                    built_project = Some(PathBuf::from(session.project_path()));
                }
                NativePluginBuildCompletion::Failure { error, .. } => {
                    let mut session = tick.session.borrow_mut();
                    session.push_console_entry(ConsoleEntry::error(error, "build"));
                    session.fail_job(
                        job_id,
                        EditorCommandErrorKind::ExternalTool,
                        "Build Plugins failed.",
                    );
                }
            }
            let enter_play = succeeded && self.deferred_play == Some(job_id);
            let chain_scripts = succeeded && self.follow_up_script_build == Some(job_id);
            // Release the lease before starting anything else: `start_script_build`
            // refuses while a build is active, and the chained build has to be able
            // to take the lease this one just gave up.
            self.finish(job_id);
            set_is_building_surfaces(tick.window, tick.floating_windows, false);
            let mut hints = vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console];
            if let Some(project_dir) = built_project {
                super::reload_editor_declarations_after_build(
                    tick.window,
                    tick.session,
                    tick.managed_editor,
                    tick.floating_windows,
                    None,
                );
                for hint in refresh_native_scripts(tick, &project_dir) {
                    if !hints.contains(&hint) {
                        hints.push(hint);
                    }
                }
            }
            sync_hints(
                tick.window,
                tick.session,
                tick.floating_windows,
                tick.thumbnails,
                &hints,
            );
            if chain_scripts {
                self.chain_script_build(tick, enter_play);
            } else if enter_play {
                if let Err(error) = tick
                    .play_presentation
                    .enter(tick.window, tick.floating_windows)
                {
                    push_console_error(
                        tick.window,
                        tick.session,
                        tick.floating_windows,
                        error.to_string(),
                        "play",
                    );
                }
            }
        }
    }

    /// Hand a project's managed half the play enter its native half just earned.
    fn chain_script_build(&mut self, tick: &BuildTick<'_>, defer_play: bool) {
        let start = self.start_script_build(
            tick.window,
            tick.session,
            tick.floating_windows,
            tick.thumbnails,
            defer_play,
        );
        if start.worker_started {
            return;
        }
        push_console_error(
            tick.window,
            tick.session,
            tick.floating_windows,
            format!(
                "Plugins are built, but the follow-up script build did not start: {}",
                start.result.message
            ),
            "build",
        );
    }
}

/// Bring the inspector's Rust script list in line with what the project's plugins
/// publish, returning the refresh hints the reload asks for.
///
/// The manifest the editor reads is rewritten from the script manifests those
/// plugins published, so no project code enters the editor process. Compiling the
/// plugin crates does not publish one - that is the project build's step - so a
/// plugin with no document yet leaves the previous list in place, as does a
/// failure, which is reported. The build itself succeeded either way.
fn refresh_native_scripts(tick: &BuildTick<'_>, project_dir: &Path) -> Vec<EditorRefreshHint> {
    if let Err(error) = acacia_editor_manifest::refresh_native_script_manifest(project_dir) {
        tick.session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::warn(
                format!("Rust script manifest refresh failed: {error}"),
                "scripting",
            ));
        return Vec::new();
    }
    tick.session
        .borrow_mut()
        .reload_native_script_behaviors()
        .refresh_hints
}
