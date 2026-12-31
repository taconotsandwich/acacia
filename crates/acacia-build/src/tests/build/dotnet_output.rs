use super::*;
use crate::build::context::TestBuildHost;
use crate::build::dotnet_output::{
    DotnetOutput, browser_engine_settings, game_engine_settings, script_engine_settings,
};
use acacia_process_supervisor::ProcessRunErrorKind;
use acacia_scripting_build::{EngineBuildSettings, WHOLE_ENGINE};
use std::time::{Duration, Instant};

const DEFINES: &str = "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_DOTNET_OUTPUT_TEST_HOLD";

fn soon() -> Option<Instant> {
    Some(Instant::now() + Duration::from_millis(150))
}

fn context() -> (tempfile::TempDir, BuildContext) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("output.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let ctx = BuildContext::new(
        directory.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    (directory, ctx)
}

#[test]
fn game_and_browser_builds_compile_the_player_engine() {
    let game = game_engine_settings(DEFINES);
    assert_eq!(game.package_defines, DEFINES);
    assert!(!game.editor && !game.browser && !game.native_aot);

    let browser = browser_engine_settings(DEFINES);
    assert_eq!(browser.package_defines, DEFINES);
    assert!(browser.browser && !browser.editor && !browser.native_aot);
}

#[test]
fn scripts_compile_against_the_editor_engine_only_for_tests_in_the_app() {
    for (test_host, editor) in [
        (None, false),
        (Some(TestBuildHost::Player), false),
        (Some(TestBuildHost::App), true),
    ] {
        let settings = script_engine_settings(DEFINES, test_host);
        assert_eq!(settings.package_defines, DEFINES, "{test_host:?}");
        assert_eq!(settings.editor, editor, "{test_host:?}");
        assert!(!settings.browser && !settings.native_aot, "{test_host:?}");
    }
}

#[test]
fn a_managed_build_holds_its_settings_root_until_it_drops() {
    let (_directory, mut ctx) = context();
    let settings = EngineBuildSettings {
        package_defines: DEFINES,
        ..WHOLE_ENGINE
    };
    let held = DotnetOutput::acquire(&ctx, &settings).unwrap();
    let root = settings.output_root(&ctx.engine_output_root);
    assert_eq!(held.arguments(), settings.msbuild_arguments(&root));

    ctx.process_deadline = soon();
    let Err(BuildError::Process(waiting)) = DotnetOutput::acquire(&ctx, &settings) else {
        panic!("a second build took a held root");
    };
    assert_eq!(waiting.kind, ProcessRunErrorKind::Deadline);

    ctx.process_deadline = None;
    ctx.process_cancellation = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)));
    let Err(BuildError::Process(waiting)) = DotnetOutput::acquire(&ctx, &settings) else {
        panic!("a canceled build took a held root");
    };
    assert_eq!(waiting.kind, ProcessRunErrorKind::Canceled);

    drop(held);
    ctx.process_cancellation = None;
    ctx.process_deadline = soon();
    DotnetOutput::acquire(&ctx, &settings).unwrap();
}

#[test]
fn a_checkouts_weaver_runs_under_the_lock_of_the_root_it_lies_in() {
    let (directory, mut ctx) = context();
    ctx.engine_output_root = directory.path().join("target");
    let weaver = directory.path().join("Acacia.Weaver.dll");
    let assembly_list = directory.path().join("assemblies.txt");
    std::fs::write(&weaver, b"not an assembly").unwrap();
    let game = directory.path().join("game.dll");
    std::fs::write(&game, b"not an assembly").unwrap();
    std::fs::write(&assembly_list, game.display().to_string()).unwrap();
    let extract = |ctx: &BuildContext| {
        crate::build::managed_metadata::emit_script_metadata(
            ctx,
            &weaver,
            &assembly_list,
            &directory.path().join("rust"),
            &directory.path().join("binary"),
        )
        .unwrap_err()
    };
    let _held = DotnetOutput::acquire(&ctx, &WHOLE_ENGINE).unwrap();

    ctx.managed_tool_source = acacia_paths::ManagedToolSource::Checkout;
    ctx.process_deadline = soon();
    let waiting = match extract(&ctx) {
        BuildError::Process(waiting) => waiting,
        error => panic!("a checkout's weaver did not wait for a held root: {error}"),
    };
    let root = WHOLE_ENGINE.output_root(&ctx.engine_output_root);
    assert_eq!(waiting.kind, ProcessRunErrorKind::Deadline);
    assert!(waiting.to_string().contains(&root.display().to_string()), "{waiting}");

    ctx.managed_tool_source = acacia_paths::ManagedToolSource::EngineDir(directory.path().to_path_buf());
    ctx.process_deadline = None;
    assert!(matches!(
        extract(&ctx),
        BuildError::ManagedBuild(error)
            if matches!(*error, crate::error::ManagedBuildError::WeaverNonZeroExit { .. })
    ));
}
