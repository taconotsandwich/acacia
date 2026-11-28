use super::*;
use crate::play_builds::PendingPlayBuilds;
use crate::play_presentation::{PlayBuildProgress, RebuildDecision};
use acacia_editor::state::ConsoleLevel;
use acacia_editor_protocol::routes::PlayAction;

fn compiling() -> Fixture {
    let mut f = Fixture::new();
    f.save_script();
    f.tick(QUIET);
    assert!(f.background.is_building());
    assert_eq!(f.builds(), 1);
    f
}

fn mark_fresh(f: &Fixture) {
    let output = f.temp.path().join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("behavior_manifest.json"), "{}").unwrap();
    assert_eq!(
        acacia_editor::project::script_build_state(f.temp.path()),
        acacia_editor::project::ScriptBuildState::Fresh,
    );
}

fn rebuild_and_play(f: &Fixture) {
    assert!(f.play.begin_build_check().unwrap());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "build check did not settle");
        match f.play.poll_build_check() {
            crate::play_builds::PlayBuildPoll::Pending => std::thread::yield_now(),
            crate::play_builds::PlayBuildPoll::Ready(Ok(check)) => {
                assert!(check.prompt().is_some());
                break;
            }
            _ => panic!("expected the rebuild choice"),
        }
    }
    let start = f
        .play
        .decide_rebuild(RebuildDecision::Build, &f.background, None)
        .unwrap()
        .unwrap();
    assert!(start.result.is_success(), "{}", start.result.message);
    assert_eq!(start.job_id, Some(f.session.borrow().jobs()[0].id));
    assert!(!f.play.status().backend_active);
    assert_eq!(f.builds(), 1);
}

fn advance(f: &Fixture) -> PlayBuildProgress {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "build check did not settle");
        let progress = f.play.advance_build_check(&f.background, None).unwrap();
        if !matches!(progress, PlayBuildProgress::Waiting) {
            return progress;
        }
        std::thread::yield_now();
    }
}

fn errors(f: &Fixture) -> Vec<String> {
    f.session
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.level == ConsoleLevel::Error)
        .map(|entry| entry.message.clone())
        .collect()
}

#[test]
fn rebuild_and_play_waits_for_the_automatic_script_build_and_enters_once() {
    let mut f = compiling();
    let image = f.temp.path().join("Game.dll");
    std::fs::write(&image, b"old image").unwrap();
    *f.builder.image_output.lock().unwrap() = Some(image.clone());
    let backend = Backend {
        script_image: Some(image),
        ..Default::default()
    };
    let entered_images = backend.entered_images.clone();
    f.session
        .borrow_mut()
        .install_play_backend(backend)
        .unwrap();
    let code = crate::test_support::editor_events::Recorder::new(&f.session);
    f.events.connect(code.clone(), &f.session.borrow());
    rebuild_and_play(&f);
    f.finish();
    assert!(f.play.status().backend_active);
    assert_eq!(
        f.session.borrow().jobs()[0].status,
        EditorJobStatus::Succeeded
    );
    assert_eq!(
        f.session.borrow().script_reload_state(),
        ScriptReloadState::Idle
    );
    assert_eq!(code.take(), ["hook exitingEditMode in Edit"]);
    f.tick(Duration::ZERO);
    assert!(code.take().is_empty());
    assert_eq!(f.builds(), 1);
    assert_eq!(*entered_images.lock().unwrap(), [b"fresh image".to_vec()]);
    assert!(errors(&f).is_empty());
}

#[test]
fn play_during_compilation_waits_without_another_rebuild_prompt() {
    let mut f = compiling();
    assert!(f.play.begin_build_check().unwrap());
    assert!(matches!(advance(&f), PlayBuildProgress::Started(Some(_))));
    assert!(!f.play.status().backend_active);
    f.finish();
    assert!(f.play.status().backend_active);
    assert_eq!(f.builds(), 1);
    assert!(errors(&f).is_empty());
}

#[test]
fn failed_automatic_script_build_reports_one_error_and_never_enters_play() {
    let mut f = compiling();
    *f.builder.failure.lock().unwrap() = Some(EditorProjectError::DotnetBuildFailed(
        "fixture compile error".into(),
    ));
    rebuild_and_play(&f);
    f.finish();
    f.tick(Duration::ZERO);
    assert!(!f.play.status().backend_active);
    let errors = errors(&f);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("Script build failed"), "{errors:?}");
    assert!(errors[0].contains("fixture compile error"));
    assert!(
        f.play.begin_build_check().unwrap(),
        "failure clears the wait"
    );
}

#[test]
fn cancelling_the_build_reports_one_error_and_never_enters_play() {
    let mut f = compiling();
    rebuild_and_play(&f);
    let job = f.session.borrow().jobs()[0].id;
    assert!(
        !f.background
            .cancel_job(&mut f.session.borrow_mut(), job)
            .is_empty()
    );
    f.finish();
    f.tick(Duration::ZERO);
    assert!(!f.play.status().backend_active);
    let errors = errors(&f);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("Build Scripts"), "{errors:?}");
    assert!(errors[0].contains("cancelled"), "{errors:?}");
    assert!(f.play.begin_build_check().unwrap());
}

#[test]
fn play_again_or_stop_cancels_entry_without_cancelling_compilation() {
    for action in ["play", "stop", "exit"] {
        let mut f = compiling();
        rebuild_and_play(&f);
        match action {
            "play" => assert!(!f.play.begin_build_check().unwrap()),
            "stop" => {
                f.play.apply(None, PlayAction::Stop).unwrap();
            }
            _ => {
                f.play.exit().unwrap();
            }
        }
        assert!(f.background.is_building());
        assert_eq!(
            f.session.borrow().jobs()[0].status,
            EditorJobStatus::Running
        );
        f.finish();
        assert_eq!(
            f.session.borrow().jobs()[0].status,
            EditorJobStatus::Succeeded
        );
        assert!(!f.play.status().backend_active);
        assert_eq!(f.builds(), 1);
        assert!(errors(&f).is_empty());
    }
}

#[test]
fn rebuild_refusal_joins_complete_sentences_naturally() {
    let f = Fixture::new();
    f.background.shutdown();
    f.play
        .build_then_play(
            &f.background,
            PendingPlayBuilds {
                scripts: true,
                native_plugins: false,
            },
            None,
        )
        .unwrap();
    assert_eq!(
        errors(&f),
        ["Play needs an up-to-date build. Background work is shut down."]
    );
    assert!(
        f.play
            .decide_rebuild(RebuildDecision::Cancel, &f.background, None)
            .unwrap()
            .is_none()
    );
}

impl crate::builds::PlatformBuilder for Builder {
    fn prepare(
        &self,
        project: &str,
        target: &str,
        profile: &str,
        run: bool,
    ) -> Result<
        acacia_editor::project::PlatformBuildParams,
        acacia_editor::project::PlatformBuildError,
    > {
        Ok(acacia_editor::project::PlatformBuildParams {
            project_dir: project.into(),
            acacia_bin: std::env::current_exe().unwrap(),
            options: acacia_editor::project::PlayerBuildOptions {
                target: Some(target.into()),
                profile: profile.into(),
                ..Default::default()
            },
            run,
        })
    }

    fn run(
        &self,
        _: &acacia_editor::project::PlatformBuildParams,
        _: &BuildCancelHandle,
        _: &mut dyn FnMut(String),
    ) -> Result<
        acacia_editor::project::PlatformBuildSummary,
        acacia_editor::project::PlatformBuildError,
    > {
        self.release.lock().unwrap().recv().unwrap();
        Ok(acacia_editor::project::PlatformBuildSummary {
            label: "Build Web (dev)".into(),
        })
    }
}

#[test]
fn a_player_build_refuses_play_with_a_natural_message() {
    let mut f = Fixture::new();
    std::fs::write(f.temp.path().join("acacia.toml"),
        "[project]\nname = \"refresh\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-script-cs\", \"acacia-platform-build\", \"acacia-platform-web\"]\n").unwrap();
    f.background.set_platform_builder(f.builder.clone());
    let start = f.background.start_player_build_for(
        &f.session,
        &f.events,
        Some(PlayerBuild::new(
            acacia_engine_packages::platform_build_target("web").unwrap(),
            "dev",
        )),
        false,
    );
    assert!(start.worker_started, "{}", start.result.message);
    let refusal = f
        .play
        .build_then_play(
            &f.background,
            PendingPlayBuilds {
                scripts: true,
                native_plugins: false,
            },
            None,
        )
        .unwrap()
        .unwrap();
    assert!(!refusal.result.is_success());
    assert_eq!(refusal.result.message, "A build is already running.");
    assert_eq!(
        errors(&f),
        ["Play needs an up-to-date build. A build is already running."]
    );
    f.finish();
    assert!(!f.play.status().backend_active);
    assert_eq!(f.session.borrow().jobs().len(), 1);
    assert_eq!(f.builds(), 0);
}

#[test]
fn play_waits_through_a_new_save_and_can_be_requested_again_after_cancel() {
    let mut f = compiling();
    rebuild_and_play(&f);
    assert!(!f.play.begin_build_check().unwrap());
    rebuild_and_play(&f);
    f.save_script();
    f.tick(QUIET);
    f.finish();
    assert!(
        !f.play.status().backend_active,
        "newer sources still need their build"
    );
    assert_eq!(f.builds(), 2);
    f.finish();
    assert!(f.play.status().backend_active);
    assert!(errors(&f).is_empty());
}

#[test]
fn a_build_that_settles_before_the_play_check_returns_is_not_rebuilt() {
    for outcome in ["success", "failure", "cancelled"] {
        let mut f = compiling();
        assert!(f.play.begin_build_check().unwrap());
        f.play.wait_for_build_check();
        match outcome {
            "failure" => {
                *f.builder.failure.lock().unwrap() = Some(EditorProjectError::DotnetBuildFailed(
                    "fixture compile error".into(),
                ));
            }
            "cancelled" => {
                let job = f.session.borrow().jobs()[0].id;
                f.background.cancel_job(&mut f.session.borrow_mut(), job);
            }
            _ => {}
        }
        f.finish();
        if outcome == "success" {
            mark_fresh(&f);
        }
        let progress = advance(&f);
        if outcome == "success" {
            assert!(
                matches!(progress, PlayBuildProgress::Started(_)),
                "completed build prompted again"
            );
            assert!(f.play.status().backend_active);
            assert!(errors(&f).is_empty());
        } else {
            assert!(
                matches!(
                    progress,
                    PlayBuildProgress::Idle | PlayBuildProgress::Started(None)
                ),
                "failed build prompted again"
            );
            assert!(!f.play.status().backend_active);
            assert_eq!(errors(&f).len(), 1);
        }
        assert_eq!(f.builds(), 1);
    }
}

#[test]
fn play_again_during_the_build_check_cancels_the_pending_request() {
    for refreshing in [false, true] {
        let mut f = compiling();
        assert!(f.play.begin_build_check().unwrap());
        f.play.wait_for_build_check();
        if refreshing {
            f.finish();
            mark_fresh(&f);
            assert!(matches!(
                f.play.advance_build_check(&f.background, None).unwrap(),
                PlayBuildProgress::Waiting
            ));
        }
        assert!(!f.play.begin_build_check().unwrap());
        if !refreshing {
            assert!(f.background.is_building());
            f.finish();
        }
        assert!(matches!(advance(&f), PlayBuildProgress::Idle));
        assert!(!f.play.status().backend_active);
        assert_eq!(f.builds(), 1);
        assert!(errors(&f).is_empty());
    }
}
