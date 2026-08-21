fn contains_bare_call(source: &str, function: &str) -> bool {
    let needle = format!("{function}(");
    source.match_indices(&needle).any(|(index, _)| {
        source[..index]
            .chars()
            .next_back()
            .is_none_or(|character| !(character.is_ascii_alphanumeric() || character == '_'))
    })
}

fn assert_play_runtime_calls_are_coordinated() {
    let app_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");
    let mut directories = vec![app_root.clone()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).expect("read app source directory") {
            let path = entry.expect("read app source entry").path();
            if path.is_dir() {
                if path.file_name().and_then(|name| name.to_str()) != Some("tests") {
                    directories.push(path);
                }
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
                continue;
            }
            let relative = path.strip_prefix(&app_root).expect("app-relative source");
            if relative == std::path::Path::new("play_runtime.rs")
                || relative == std::path::Path::new("play_actions/presentation.rs")
            {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("read app source");
            for direct_runtime_call in ["enter_play", "exit_play"] {
                assert!(
                    !contains_bare_call(&source, direct_runtime_call),
                    "{} bypasses PlayPresentation through `{direct_runtime_call}`",
                    relative.display()
                );
            }
        }
    }
}

#[test]
fn ui_and_live_play_paths_share_one_preconstructed_presentation() {
    let action_context = include_str!("../../app/action_context.rs");
    let application = include_str!("../../app/application.rs");
    let coordinator = include_str!("../../app/play_actions.rs");
    let controls = include_str!("../../app/play_actions/control.rs");
    let session = include_str!("../../app/play_actions/session.rs");
    let presentation = include_str!("../../app/play_actions/presentation.rs");
    let live = include_str!("../../app/live_game_view_control.rs");
    let builds = include_str!("../../app/background_work/builds.rs");
    let script_build = include_str!("../../app/script_build.rs");

    assert!(coordinator.contains("actions: &ActionContext"));
    assert!(action_context.contains("play_presentation: PlayPresentation,"));
    assert!(action_context.contains("fn play_presentation(&self) -> &PlayPresentation"));
    assert_eq!(application.matches("PlayPresentation::new(").count(), 1);
    assert!(!coordinator.contains("PlayPresentation::new("));
    for source in [live, builds, script_build] {
        assert!(source.contains("PlayPresentation"));
    }
    for source in [controls, session] {
        assert!(source.contains("play_presentation()"));
        assert!(source.contains("context.ui().floating_windows()"));
        assert!(!source.contains("PlayPresentation::new("));
    }
    assert!(
        live.contains("floating_windows: &FloatingWindows")
            && live.contains("presentation.apply(window, floating_windows, action)"),
        "live play must pass the explicit floating-window owner through PlayPresentation"
    );

    for duplicated in [
        "step_play_world(",
        "apply_runtime_snapshot(",
        "game_view_render_metrics_with_fallback(",
        "pause_play_mode()",
        "resume_play_mode()",
    ] {
        assert!(
            !controls.contains(duplicated),
            "toolbar controls retained duplicated play projection `{duplicated}`"
        );
        assert!(
            !live.contains(duplicated),
            "live Game View retained duplicated play projection `{duplicated}`"
        );
    }

    for owned in [
        "pub(in crate::app) fn enter(",
        "pub(in crate::app) fn pause(",
        "pub(in crate::app) fn step(",
        "pub(in crate::app) fn exit(",
        "step_play_frame(frames.max(1), viewport_size)",
        "self.render.request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS)",
    ] {
        assert!(
            presentation.contains(owned),
            "PlayPresentation must own `{owned}`"
        );
    }

    assert_play_runtime_calls_are_coordinated();
    assert!(builds.contains(".enter(tick.window, tick.floating_windows)"));
    assert!(script_build.contains("play_presentation.exit(window, floating_windows)"));
}

#[test]
fn host_capable_play_methods_return_canonical_command_results() {
    let presentation = include_str!("../../app/play_actions/presentation.rs");
    let runtime = include_str!("../../app/play_runtime.rs");

    assert!(presentation.contains("Result<EditorCommandResult, String>"));
    assert!(presentation.contains("matching `EditorApplication.StepFrame` exactly"));
    assert!(runtime.contains(") -> Result<EditorCommandResult, String> {"));
    assert!(runtime.contains("let command = session.enter_play_mode()?;"));
    assert!(runtime.contains("let command = session.borrow_mut().exit_play_mode()?;"));
}
