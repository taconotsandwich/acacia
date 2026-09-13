fn struct_body<'a>(source: &'a str, declaration: &str) -> &'a str {
    let start = source
        .find(declaration)
        .unwrap_or_else(|| panic!("missing `{declaration}`"));
    let body = &source[start + declaration.len()..];
    let end = body
        .find("\n}")
        .unwrap_or_else(|| panic!("unterminated `{declaration}`"));
    &body[..end]
}

fn app_rust_sources(root: &std::path::Path, sources: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(root).expect("read app source directory") {
        let path = entry.expect("read app source entry").path();
        if path.is_dir() {
            if path.file_name().and_then(|name| name.to_str()) != Some("tests") {
                app_rust_sources(&path, sources);
            }
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
            sources.push(path);
        }
    }
}

#[test]
fn background_work_coordinator_owns_the_shell_background_state() {
    let coordinator = include_str!("../../app/background_work.rs");
    let builds = include_str!("../../app/background_work/builds.rs");
    let watcher = include_str!("../../../../acacia-editor-host/src/import_watcher.rs");
    let application = include_str!("../../app/application.rs");
    let state = struct_body(coordinator, "struct BackgroundWorkState {");
    let owner = struct_body(coordinator, "pub(super) struct BackgroundWorkCoordinator {");
    let build_state = struct_body(builds, "pub(super) struct BuildWork {");

    assert!(
        !coordinator.contains("ActionContext"),
        "background work must expose cohesive tick inputs, not depend on ActionContext"
    );

    for field in [
        "logs: LogCollectorReceiver,",
        "builds: BuildWork,",
        "import_watcher: Option<ImportWatcher>,",
        "imported_asset_actions: ImportedAssetActionTracker,",
        "last_import_action_scan: Instant,",
        "thumbnail_renderer: ViewportRenderer,",
        "thumbnail_queue: ThumbnailQueue,",
        "project_windows: Rc<ProjectWindowCoordinator>,",
    ] {
        assert!(
            state.contains(field),
            "BackgroundWorkState must solely retain `{field}`"
        );
    }
    for field in [
        "script_tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,",
        "script_rx: std::sync::mpsc::Receiver<BuildScriptsCompletion>,",
        "platform_tx: std::sync::mpsc::Sender<PlatformBuildMessage>,",
        "platform_rx: std::sync::mpsc::Receiver<PlatformBuildMessage>,",
        "active: Option<ActiveBuild>,",
        "deferred_play: Option<EditorJobId>,",
    ] {
        assert!(
            build_state.contains(field),
            "BuildWork must retain `{field}`"
        );
    }
    assert!(builds.contains("worker: Option<JoinHandle<()>>,"));
    assert!(watcher.contains("worker_threads: Vec<JoinHandle<()>>,"));
    assert_eq!(
        coordinator
            .matches("thumbnail_renderer: ViewportRenderer,")
            .count(),
        2,
        "the thumbnail renderer may appear only as owned state and its constructor input"
    );
    assert!(owner.contains("state: RefCell<Option<BackgroundWorkState>>,"));
    assert!(
        !owner.contains("Rc<"),
        "background work must not hide shared ownership inside its coordinator"
    );
    let declaration = coordinator
        .find("pub(super) struct BackgroundWorkCoordinator {")
        .expect("background coordinator declaration");
    let derives_clone = coordinator[..declaration]
        .lines()
        .rev()
        .take_while(|line| line.trim_start().starts_with("#["))
        .any(|line| line.contains("Clone"));
    assert!(
        !derives_clone && !coordinator.contains("Clone for BackgroundWorkCoordinator"),
        "the application graph must single-own background work"
    );
    assert_eq!(
        application
            .matches("BackgroundWorkCoordinator::new(")
            .count(),
        1,
        "EditorApplication must construct one background-work owner"
    );
    assert!(application.contains("let background = BackgroundWorkCoordinator::new("));
    assert!(application.contains("log_rx,"));
    assert!(application.contains("thumbnail_renderer,"));
    assert!(application.contains("Rc::clone(&project_windows),"));

    let app_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");
    let mut sources = Vec::new();
    app_rust_sources(&app_root, &mut sources);
    let construction_count = sources
        .iter()
        .map(|path| std::fs::read_to_string(path).expect("read app Rust source"))
        .map(|source| {
            source
                .split("\n#[cfg(test)]")
                .next()
                .unwrap_or(&source)
                .matches("BackgroundWorkCoordinator::new(")
                .count()
        })
        .sum::<usize>();
    assert_eq!(
        construction_count, 1,
        "only EditorApplication may construct background work"
    );
}

#[test]
fn raw_background_resources_do_not_escape_the_background_work_subtree() {
    let app_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");
    let owner = app_root.join("background_work.rs");
    let owner_subtree = app_root.join("background_work");
    let mut sources = Vec::new();
    app_rust_sources(&app_root, &mut sources);

    for path in sources {
        if path == owner || path.starts_with(&owner_subtree) {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("read app Rust source");
        let production = source.split("\n#[cfg(test)]").next().unwrap_or(&source);
        for raw_resource in [
            "LogCollectorReceiver",
            "BackgroundWorkState",
            "BuildWork",
            "ActiveBuild",
            "BuildCancelHandle",
            "BuildScriptsCompletion",
            "PlatformBuildMessage",
            "ImportWatcher",
            "ImportedAssetActionTracker",
            "ThumbnailQueue",
            "active_build",
            "pending_play",
            "build_tx",
            "build_rx",
            "script_tx:",
            "script_rx:",
            "platform_tx:",
            "platform_rx:",
            "deferred_play:",
        ] {
            assert!(
                !production.contains(raw_resource),
                "{} leaked background resource `{raw_resource}`",
                path.display()
            );
        }
    }
}

#[test]
fn timer_finishes_visible_surface_work_before_background_tick() {
    let timer = include_str!("../../app/render_timer.rs");
    let visible = timer
        .find("render.drive_visible_surfaces(")
        .expect("timer must drive the visible render aggregate");
    let background = timer
        .find("actions.background().tick(BackgroundWorkTick {")
        .expect("timer must advance background work");

    assert!(
        visible < background,
        "visible rendering and presentation must finish before background work"
    );
    assert_eq!(
        timer
            .matches("actions.background().tick(BackgroundWorkTick {")
            .count(),
        1
    );
    for leaked_driver in [
        "drive_thumbnail_surface(",
        "build_import_watcher(",
        "try_recv()",
        "reap_finished_children(",
    ] {
        assert!(
            !timer.contains(leaked_driver),
            "render timer must cross the coordinator boundary, not call `{leaked_driver}`"
        );
    }
}

#[test]
fn editor_application_teardown_stops_background_drivers_before_render_resources() {
    let application = include_str!("../../app/application.rs");
    let mut cursor = application
        .find("drop(self.live_endpoint.take())")
        .expect("live transport must have explicit teardown");
    for step in [
        "drop(self.viewport_timer.take())",
        "actions.background().shutdown()",
        "actions.ui().floating_windows().release_all_windows()",
        "actions.render().shutdown()",
        "actions.ui().thumbnails().clear_all()",
        "actions.ui().toasts().clear()",
        "drop(viewport_input)",
        "drop(actions)",
        "drop(self.window.take())",
        "drop(self.gpu_context.take())",
    ] {
        cursor = application[cursor..]
            .find(step)
            .map(|index| cursor + index)
            .unwrap_or_else(|| panic!("EditorApplication teardown must contain `{step}` in order"));
    }
}

#[test]
fn project_window_teardown_reaps_without_killing_live_siblings() {
    let source = include_str!("../../../../acacia-editor-host/src/project_window.rs");
    let production = source.split("\n#[cfg(test)]").next().unwrap_or(source);

    assert!(production.contains("children: RefCell<Vec<Child>>,"));
    assert!(production.contains("child.try_wait()"));
    assert!(production.contains("impl Drop for ProjectWindowCoordinator"));
    assert!(production.contains("reap_finished_children(self.children.get_mut());"));
    for blocking_or_destructive in [".kill(", ".wait(", ".wait_with_output(", "kill_on_drop"] {
        assert!(
            !production.contains(blocking_or_destructive),
            "sibling editor lifecycle must not use `{blocking_or_destructive}`"
        );
    }
}

#[test]
fn cancellation_keeps_the_active_build_lease_until_completion() {
    let builds = include_str!("../../app/background_work/builds.rs");
    let cancel_start = builds
        .find("fn request_cancel(&mut self, job_id: EditorJobId)")
        .expect("BuildWork must have a focused cancellation request");
    let finish_start = builds[cancel_start..]
        .find("fn finish(&mut self, job_id: EditorJobId)")
        .map(|index| cancel_start + index)
        .expect("BuildWork must have a focused completion boundary");
    let cancel = &builds[cancel_start..finish_start];
    let finish = &builds[finish_start..];

    assert!(cancel.contains("self.active\n            .as_ref()"));
    assert!(cancel.contains("active.cancel.cancel();"));
    assert!(
        !cancel.contains("self.active.take()") && !cancel.contains("self.active = None"),
        "requesting cancellation must retain the exclusive build lease"
    );
    assert!(
        finish.contains("self.active.take()"),
        "only completion may release the active build lease"
    );

    let cancel_job_start = builds
        .find("pub(super) fn cancel_job(")
        .expect("BuildWork must expose job cancellation");
    let tick_start = builds[cancel_job_start..]
        .find("pub(super) fn tick(")
        .map(|index| cancel_job_start + index)
        .expect("cancel_job must be followed by tick");
    let cancel_job = &builds[cancel_job_start..tick_start];
    assert!(cancel_job.contains("let Some(active_kind) = self.request_cancel(job_id) else"));
    assert!(cancel_job.contains("return false;"));
    assert!(cancel_job.contains("if active_kind == BuildKind::Scripts"));
    assert!(cancel_job.contains("set_script_reload_state(ScriptReloadState::Idle)"));
    assert_eq!(
        cancel_job
            .matches("set_script_reload_state(ScriptReloadState::Idle)")
            .count(),
        1,
        "only cancellation of the active script build may reset script reload state"
    );
}
