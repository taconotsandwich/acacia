use super::*;

#[test]
fn canceled_build_requests_stop_before_project_resolution_for_every_host() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("absent-project");
    for host in [TestHost::App, TestHost::Editor, TestHost::Player] {
        let request = TestBuildRequest {
            host,
            ..Default::default()
        };
        let failure = project_image(
            &project,
            request,
            &Default::default(),
            None,
            &Arc::new(AtomicBool::new(true)),
        )
        .unwrap_err();
        assert_eq!(failure.kind, FailureKind::Canceled, "{host:?}: {failure}");
        assert!(!project.exists());
    }
}

#[test]
fn incompatible_host_target_requests_fail_before_resolving_a_project() {
    let directory = tempfile::tempdir().unwrap();
    for request in [
        TestBuildRequest {
            target: TestTarget::Web,
            ..Default::default()
        },
        TestBuildRequest {
            host: TestHost::Editor,
            runtime: TestRuntime::Nativeaot,
            ..Default::default()
        },
    ] {
        let failure = project_image(
            &directory.path().join("absent-project"),
            request,
            &Default::default(),
            None,
            &Arc::new(AtomicBool::new(false)),
        )
        .unwrap_err();
        assert_eq!(failure.kind, FailureKind::Capability);
    }
}

#[test]
fn player_runtime_requests_reach_the_builders_effective_runtime() {
    use acacia_build::{BuildProfile, ManagedHostMode, TargetPlatform, resolve_managed_host_mode};
    for target in [
        TargetPlatform::MacOS,
        TargetPlatform::Linux,
        TargetPlatform::Windows,
        TargetPlatform::Android,
        TargetPlatform::IosSimulator,
    ] {
        for runtime in [TestRuntime::Default, TestRuntime::Coreclr, TestRuntime::Nativeaot] {
            if target.requires_nativeaot() && runtime == TestRuntime::Coreclr {
                continue;
            }
            let (profile, mode) = player_runtime(target, runtime).unwrap();
            if let Some(mode) = mode {
                acacia_build::validate_managed_mode_override(target, profile, mode).unwrap();
            }
            let effective = resolve_managed_host_mode(target, profile, mode, target).unwrap();
            let expected = if target.requires_nativeaot() || runtime == TestRuntime::Nativeaot {
                ManagedHostMode::NativeAot
            } else {
                ManagedHostMode::CoreClr
            };
            assert_eq!(effective, expected, "{target:?}/{runtime:?}");
            assert_eq!(profile == BuildProfile::Release, runtime != TestRuntime::Default);
            if target.requires_nativeaot() {
                assert!(mode.is_none(), "fixed mobile runtime must not receive a CLI override");
            }
        }
    }
    assert_eq!(
        player_runtime(TargetPlatform::Web, TestRuntime::Default).unwrap(),
        (BuildProfile::Dev, None)
    );
}

#[test]
fn unsupported_player_runtimes_fail_before_resolving_a_project() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("absent-project");
    for (target, runtime) in [
        (TestTarget::Android, TestRuntime::Coreclr),
        (TestTarget::IosSimulator, TestRuntime::Coreclr),
        (TestTarget::Web, TestRuntime::Coreclr),
        (TestTarget::Web, TestRuntime::Nativeaot),
    ] {
        let request = TestBuildRequest {
            host: TestHost::Player,
            target,
            runtime,
            ..Default::default()
        };
        let folder = acacia_run::RunFolder::new(&project);
        let failure = project_image(
            &project,
            request,
            &Default::default(),
            Some(&folder),
            &Arc::new(AtomicBool::new(false)),
        )
        .unwrap_err();
        assert_eq!(
            failure.kind,
            FailureKind::Capability,
            "{target:?}/{runtime:?}: {failure}"
        );
        assert!(!project.exists());
    }
}

#[test]
fn a_player_build_of_a_run_bundles_into_its_folder_and_one_without_into_its_product() {
    use acacia_build::TargetPlatform;
    let project = tempfile::tempdir().unwrap();
    let folder = acacia_run::RunFolder::new(project.path());
    for target in [
        TargetPlatform::detect_host(),
        TargetPlatform::Web,
        TargetPlatform::Android,
        TargetPlatform::IosSimulator,
    ] {
        let overrides = acacia_build::EnvOverrides {
            frame_timing: true,
            ..Default::default()
        };
        let of_run = player_build_options(target, TestRuntime::Default, &overrides, Some(&folder)).unwrap();
        let bundle_dir = of_run.options.bundle_dir.clone().unwrap();
        assert_eq!(bundle_dir, folder.bundle_dir(RuntimeRole::Client, target).unwrap());
        assert_eq!(
            bundle_dir.parent().unwrap().parent().unwrap(),
            project.path().join("builds/runs"),
            "{target:?}"
        );
        assert_eq!(of_run.target, target);
        assert_eq!(of_run.options.overrides, overrides);
        let alone = player_build_options(target, TestRuntime::Default, &overrides, None).unwrap();
        assert_eq!(alone.options.bundle_dir, None, "{target:?}");
        assert_eq!(alone.options.overrides, overrides);
    }
}

#[test]
fn native_discovery_image_prepares_editor_imports_before_plugin_resolution_or_publish() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("project");
    std::fs::create_dir_all(project.join("caches")).unwrap();
    std::fs::write(
        project.join("prep-order.acaprj"),
        concat!(
            "[project]\n",
            "[engine]\nversion = \"0.1.0\"\n",
            "[engine.packages]\nenabled = []\n",
            "[native_plugins]\nmissing = { path = \"missing-plugin\" }\n",
        ),
    )
    .unwrap();
    // A regular file where the import store directory belongs ensures import
    // preparation fails even when a worker binary happens to be staged beside
    // this test executable.
    std::fs::write(project.join("caches/imports"), b"not-a-store-directory").unwrap();

    let failure = project_image(
        &project,
        TestBuildRequest::default(),
        &Default::default(),
        None,
        &Arc::new(AtomicBool::new(false)),
    )
    .unwrap_err();
    assert_eq!(failure.kind, FailureKind::Setup, "{failure}");
    assert!(
        failure.message.contains("import"),
        "expected import preparation failure before plugin resolution, got: {failure}"
    );
    assert!(
        !failure.message.contains("missing-plugin"),
        "import preparation must run before native plugin resolution: {failure}"
    );
    assert!(
        !acacia_project::native_plugins::play_image::image_root(&project).exists(),
        "no native play image should be generated or published when import preparation fails"
    );
}

#[test]
fn import_failure_maps_cancellation_timeout_and_setup_kinds() {
    let target = acacia_asset::ImportTarget::editor();
    let context = acacia_import::ImportFailureContext::Project {
        project_root: "project".to_owned(),
    };
    for (kind, expected) in [
        (acacia_import::ImportFailureKind::Canceled, FailureKind::Canceled),
        (acacia_import::ImportFailureKind::TimedOut, FailureKind::Timeout),
        (acacia_import::ImportFailureKind::StoreRejected, FailureKind::Setup),
    ] {
        let error = acacia_import::ImportFailure::new(
            acacia_import::ImportFailurePhase::Preparation,
            kind,
            target.clone(),
            context.clone(),
            "synthetic import failure",
        )
        .unwrap();
        let failure = import_failure(error);
        assert_eq!(failure.kind, expected, "{kind:?}: {failure}");
    }
}

struct FakeHostImageStages {
    log: Vec<String>,
    cancel_on: Option<(&'static str, FailureKind)>,
    set_cancel_after: Option<(&'static str, Arc<AtomicBool>)>,
}

impl FakeHostImageStages {
    fn new() -> Self {
        Self {
            log: Vec::new(),
            cancel_on: None,
            set_cancel_after: None,
        }
    }

    fn record(&mut self, name: &'static str) -> Result<(), TestFailure> {
        self.log.push(name.to_owned());
        if let Some((target, kind)) = self.cancel_on
            && target == name
        {
            return Err(TestFailure::new(kind, format!("synthetic {name} failure")));
        }
        if let Some((target, flag)) = &self.set_cancel_after
            && *target == name
        {
            flag.store(true, Ordering::Release);
        }
        Ok(())
    }
}

impl HostImageStages for FakeHostImageStages {
    type Built = ProjectTestImage;

    fn import_assets(&mut self) -> Result<(), TestFailure> {
        self.record("import")
    }

    fn run_native_build_steps(&mut self) -> Result<(), TestFailure> {
        self.record("native")
    }

    fn compile_scripts(&mut self) -> Result<(), TestFailure> {
        self.record("scripts")
    }

    fn build_native_plugins(&mut self) -> Result<Vec<ResolvedNativePlugin>, TestFailure> {
        self.record("plugins")?;
        Ok(Vec::new())
    }

    fn compile_test_image(
        &mut self,
        tests: ProjectTestImage,
        _plugins: Vec<ResolvedNativePlugin>,
    ) -> Result<ProjectTestImage, TestFailure> {
        self.record("compile")?;
        Ok(tests)
    }

    fn publish_test_image(&mut self, built: ProjectTestImage) -> Result<TestImage, TestFailure> {
        self.record("publish")?;
        let name = match built {
            ProjectTestImage::App => "app-test-image",
            ProjectTestImage::Editor => "editor-test-image",
            ProjectTestImage::None => "none",
        };
        Ok(TestImage::native(std::path::PathBuf::from(name)))
    }
}

fn write_plan_fixture(
    root: &Path,
    native_step_target: Option<&str>,
    with_scripts: bool,
    with_plugin: bool,
) -> ProjectManifest {
    let mut manifest = String::from("[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n");
    if let Some(target) = native_step_target {
        manifest.push_str(&format!(
            "[build.native.prep]\nrun = [\"true\"]\ntargets = [\"{target}\"]\n\
             [build.native.prep.outputs]\n\"{target}\" = [\"out.txt\"]\n"
        ));
    }
    if with_plugin {
        manifest.push_str("[native_plugins]\nhelper = { path = \"plugins/helper\" }\n");
    }
    std::fs::write(root.join("progress-fixture.acaprj"), manifest).unwrap();
    if with_scripts {
        let scripts = root.join("assets/scripts/csharp");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(scripts.join("Game.csproj"), "<Project />\n").unwrap();
    }
    ProjectManifest::load(root).unwrap()
}

#[test]
fn app_and_editor_image_builds_report_only_stages_that_run_up_to_n_of_n() {
    let host_token = acacia_project::bundle_staging::host_platform_token();
    let other_target = if host_token == "windows" { "linux" } else { "windows" };

    for tests in [ProjectTestImage::App, ProjectTestImage::Editor] {
        for has_native in [false, true] {
            for has_scripts in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let manifest = write_plan_fixture(
                    dir.path(),
                    if has_native {
                        Some(host_token)
                    } else {
                        Some(other_target)
                    },
                    has_scripts,
                    false,
                );
                let plan = ImageBuildPlan::for_project(dir.path(), &manifest);
                assert_eq!(plan.run_native_build_steps, has_native);
                assert_eq!(plan.compile_scripts, has_scripts);
                assert!(!plan.build_native_plugins);
                let expected_total = 3 + usize::from(has_native) + usize::from(has_scripts);
                assert_eq!(plan.total_stages(), expected_total);

                let mut output = Vec::new();
                let mut progress = BuildProgress::new(&mut output, plan.total_stages());
                let mut stages = FakeHostImageStages::new();
                let image = run_host_image_stages(plan, tests, &mut progress, &mut stages).unwrap();
                let expected_bin = match tests {
                    ProjectTestImage::App => "app-test-image",
                    ProjectTestImage::Editor => "editor-test-image",
                    ProjectTestImage::None => unreachable!(),
                };
                assert_eq!(image.artifact, Path::new(expected_bin));

                let text = String::from_utf8(output).unwrap();
                let lines: Vec<&str> = text.lines().collect();
                assert_eq!(
                    lines.len(),
                    expected_total * 2,
                    "{tests:?} native={has_native} scripts={has_scripts}: {text}"
                );
                assert!(
                    lines[0].starts_with(&format!("[build 1/{expected_total}] assets: import project assets")),
                    "{text}"
                );
                assert!(
                    lines.last().unwrap().starts_with(&format!(
                        "[build {expected_total}/{expected_total}] test: completed in "
                    )),
                    "last line must read {expected_total}/{expected_total}: {text}"
                );
                assert_eq!(text.contains("native: run native build steps"), has_native, "{text}");
                assert_eq!(text.contains("scripting: compile C# scripts"), has_scripts, "{text}");
                assert!(!text.contains("build native plugins"), "{text}");
                assert!(text.contains("test: compile test image"), "{text}");
                assert!(text.contains("test: publish test image"), "{text}");
                assert!(stages.log.contains(&"scripts".to_owned()));
            }
        }
    }

    // A declared crate plugin adds BuildNativePlugins so the total rises to 6/6.
    let dir = tempfile::tempdir().unwrap();
    let manifest = write_plan_fixture(dir.path(), Some(host_token), true, true);
    let plan = ImageBuildPlan::for_project(dir.path(), &manifest);
    assert_eq!(plan.total_stages(), 6);
    let mut output = Vec::new();
    let mut progress = BuildProgress::new(&mut output, plan.total_stages());
    let mut stages = FakeHostImageStages::new();
    run_host_image_stages(plan, ProjectTestImage::Editor, &mut progress, &mut stages).unwrap();
    let text = String::from_utf8(output).unwrap();
    assert!(text.contains("[build 4/6] scripting: build native plugins"), "{text}");
    assert!(text.contains("[build 6/6] test: completed in "), "{text}");
}

#[test]
fn canceled_test_image_stage_prints_canceled_not_failed_and_stops_subsequent_stages() {
    let plan = ImageBuildPlan {
        run_native_build_steps: false,
        compile_scripts: false,
        build_native_plugins: false,
    };

    // Canceled during a stage prints "canceled", never "failed".
    let mut output = Vec::new();
    let mut progress = BuildProgress::new(&mut output, plan.total_stages());
    let mut stages = FakeHostImageStages::new();
    stages.cancel_on = Some(("compile", FailureKind::Canceled));
    let failure = run_host_image_stages(plan, ProjectTestImage::App, &mut progress, &mut stages).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Canceled);
    let text = String::from_utf8(output).unwrap();
    assert!(text.contains("[build 2/3] test: canceled after"), "{text}");
    assert!(!text.contains("failed"), "{text}");
    assert!(!stages.log.contains(&"publish".to_owned()));

    // Canceled between stages stops before the next stage begins.
    let plan_with_scripts = ImageBuildPlan {
        run_native_build_steps: false,
        compile_scripts: true,
        build_native_plugins: false,
    };
    let flag = Arc::new(AtomicBool::new(false));
    let mut output = Vec::new();
    let mut progress =
        BuildProgress::new(&mut output, plan_with_scripts.total_stages()).with_cancellation(Some(Arc::clone(&flag)));
    let mut stages = FakeHostImageStages::new();
    stages.set_cancel_after = Some(("import", Arc::clone(&flag)));
    let failure =
        run_host_image_stages(plan_with_scripts, ProjectTestImage::Editor, &mut progress, &mut stages).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Canceled);
    assert_eq!(stages.log, ["import"]);
    let text = String::from_utf8(output).unwrap();
    assert!(!text.contains("[build 2/4]"), "{text}");

    // An expired deadline surfaces as Timeout before starting a stage.
    let mut output = Vec::new();
    let expired = std::time::Instant::now() - std::time::Duration::from_secs(1);
    let mut progress = BuildProgress::new(&mut output, plan.total_stages()).with_deadline(Some(expired));
    let mut stages = FakeHostImageStages::new();
    let failure = run_host_image_stages(plan, ProjectTestImage::App, &mut progress, &mut stages).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Timeout);
    assert!(stages.log.is_empty());
}

struct RealCompileScriptsHarness<'a> {
    real: RealHostImageStages<'a>,
}

impl HostImageStages for RealCompileScriptsHarness<'_> {
    type Built = ProjectTestImage;

    fn import_assets(&mut self) -> Result<(), TestFailure> {
        Ok(())
    }

    fn run_native_build_steps(&mut self) -> Result<(), TestFailure> {
        Ok(())
    }

    fn compile_scripts(&mut self) -> Result<(), TestFailure> {
        self.real.compile_scripts()
    }

    fn build_native_plugins(&mut self) -> Result<Vec<ResolvedNativePlugin>, TestFailure> {
        Ok(Vec::new())
    }

    fn compile_test_image(
        &mut self,
        tests: ProjectTestImage,
        _plugins: Vec<ResolvedNativePlugin>,
    ) -> Result<ProjectTestImage, TestFailure> {
        Ok(tests)
    }

    fn publish_test_image(&mut self, built: ProjectTestImage) -> Result<TestImage, TestFailure> {
        let name = match built {
            ProjectTestImage::App => "app-test-image",
            ProjectTestImage::Editor => "editor-test-image",
            ProjectTestImage::None => "none",
        };
        Ok(TestImage::native(std::path::PathBuf::from(name)))
    }
}

#[test]
fn project_without_entry_csproj_still_refuses_package_script_exports_for_app_and_editor() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    std::fs::create_dir_all(project.join("assets")).unwrap();
    std::fs::write(
        project.join("pkg-scripts.acaprj"),
        concat!(
            "[project]\n",
            "[engine]\nversion = \"0.1.0\"\n",
            "[engine.packages]\nenabled = []\n",
            "[packages]\npixel-fx = { path = \"packages/pixel-fx\" }\n",
        ),
    )
    .unwrap();
    let package = project.join("packages/pixel-fx");
    std::fs::create_dir_all(package.join("scripts")).unwrap();
    std::fs::create_dir_all(package.join("dotnet/PixelFx")).unwrap();
    std::fs::write(
        package.join("package.toml"),
        "[package]\nname = \"pixel-fx\"\nversion = \"0.1.0\"\n[exports]\nscripts = [\"scripts/*.cs\"]\n",
    )
    .unwrap();
    std::fs::write(package.join("scripts/Spin.cs"), "public sealed class Spin {}").unwrap();
    std::fs::write(package.join("dotnet/PixelFx/PixelFx.csproj"), "<Project />").unwrap();

    let manifest = ProjectManifest::load(project).unwrap();
    let plan = ImageBuildPlan::for_project(project, &manifest);
    assert!(!plan.compile_scripts);
    assert_eq!(plan.total_stages(), 3);

    let expected = acacia_build::error::ManagedBuildError::PackageScriptExportsRequireEntryProject.to_string();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let canceled = Arc::new(AtomicBool::new(false));
    for tests in [ProjectTestImage::App, ProjectTestImage::Editor] {
        let mut output = Vec::new();
        let mut progress = BuildProgress::new(&mut output, plan.total_stages())
            .with_cancellation(Some(Arc::clone(&canceled)))
            .with_deadline(Some(deadline));
        let mut harness = RealCompileScriptsHarness {
            real: RealHostImageStages {
                project,
                manifest: &manifest,
                deadline,
                canceled: &canceled,
            },
        };
        let failure = run_host_image_stages(plan, tests, &mut progress, &mut harness).unwrap_err();
        assert_eq!(failure.kind, FailureKind::Setup, "{tests:?}: {failure}");
        assert!(
            failure.message.contains(&expected),
            "{tests:?}: expected '{expected}', got: {failure}"
        );
        let text = String::from_utf8(output).unwrap();
        assert!(
            !text.contains("compile C# scripts"),
            "no-csproj check must not count as a CompileScripts stage: {text}"
        );
    }

    // Without a .csproj or script-exporting packages, the uncounted call clears
    // stale managed output and finishes at 3/3 without a CompileScripts stage.
    let plain_dir = tempfile::tempdir().unwrap();
    let plain = plain_dir.path();
    std::fs::write(
        plain.join("plain.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let stale_dir = acacia_paths::editor_scripts_native_dir(plain);
    std::fs::create_dir_all(&stale_dir).unwrap();
    std::fs::write(stale_dir.join("Stale.dll"), "stale").unwrap();

    let plain_manifest = ProjectManifest::load(plain).unwrap();
    let plain_plan = ImageBuildPlan::for_project(plain, &plain_manifest);
    assert!(!plain_plan.compile_scripts);
    assert_eq!(plain_plan.total_stages(), 3);
    let mut output = Vec::new();
    let mut progress = BuildProgress::new(&mut output, plain_plan.total_stages())
        .with_cancellation(Some(Arc::clone(&canceled)))
        .with_deadline(Some(deadline));
    let mut harness = RealCompileScriptsHarness {
        real: RealHostImageStages {
            project: plain,
            manifest: &plain_manifest,
            deadline,
            canceled: &canceled,
        },
    };
    run_host_image_stages(plain_plan, ProjectTestImage::App, &mut progress, &mut harness).unwrap();
    assert_eq!(std::fs::read_dir(&stale_dir).unwrap().count(), 0);
    let text = String::from_utf8(output).unwrap();
    assert!(!text.contains("compile C# scripts"), "{text}");
    assert!(text.contains("[build 3/3] test: completed in "), "{text}");
}

#[test]
fn play_test_build_failure_appends_duplicate_global_allocator_note_only_on_e0152() {
    let e0152 = format_play_test_build_failure(
        "exit status: 101",
        "error[E0152]: duplicate lang item in crate `dep`: `global_allocator`.\n",
    );
    assert_eq!(e0152.kind, FailureKind::Setup);
    assert!(e0152.message.contains("ProcessCountingAllocator"), "{}", e0152.message);
    assert!(
        e0152.message.contains("removing #[global_allocator]"),
        "{}",
        e0152.message
    );
    assert!(
        !e0152.message.contains("#[cfg(not(feature = \"acacia-tests\"))]"),
        "{}",
        e0152.message
    );

    let unrelated = format_play_test_build_failure("exit status: 101", "error[E0425]: cannot find value `x`\n");
    assert_eq!(unrelated.kind, FailureKind::Setup);
    assert!(
        !unrelated.message.contains("ProcessCountingAllocator"),
        "{}",
        unrelated.message
    );
}
