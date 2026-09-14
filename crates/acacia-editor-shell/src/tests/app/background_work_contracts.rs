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
