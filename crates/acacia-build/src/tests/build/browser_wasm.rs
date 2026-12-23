use super::*;
use crate::{
    build::context::TestBuildHost,
    platform::{BuildProfile, TargetPlatform},
};
use acacia_asset::RuntimeRole;

fn context(project: &Path, testing: bool) -> BuildContext {
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"browser-cache\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut context = BuildContext::new(
        project,
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    if testing {
        context.use_test_host(TestBuildHost::Player);
    }
    context
}

fn write_native_assets(directory: &Path, content: &str) {
    std::fs::create_dir_all(directory).unwrap();
    for name in ["dotnet.native.wasm", "dotnet.native.js", "dotnet.native.worker.mjs"] {
        std::fs::write(directory.join(name), content).unwrap();
    }
}

fn receipt(context: &BuildContext, configuration: &str) -> BrowserPublishReceipt {
    BrowserPublishReceipt::capture(context, "10.0.403", &[configuration.to_owned()], &[]).unwrap()
}

#[test]
fn browser_relinked_staging_and_cleanup_follow_the_selected_build_cache() {
    for testing in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let context = context(directory.path(), testing);
        let ordinary_cache = acacia_paths::project_cache_dir(directory.path()).join("client/web/dev/scripts");
        let test_cache = acacia_paths::project_cache_dir(directory.path()).join("tests/web/dev/project-tests");
        let suffix = "Debug/net10.0/browser-wasm/wasm/for-publish";
        let ordinary_native = ordinary_cache.join("obj/Game").join(suffix);
        let test_native = test_cache.join("obj/Game").join(suffix);
        write_native_assets(&ordinary_native, "ordinary");
        write_native_assets(&test_native, "test");
        let (selected_cache, other_native) = if testing {
            (&test_cache, &ordinary_native)
        } else {
            (&ordinary_cache, &test_native)
        };
        let other_configuration = selected_cache.join("obj/Game/Release/net10.0/browser-wasm/wasm/for-publish");
        write_native_assets(&other_configuration, "release");
        let other_entry = selected_cache.join("obj/OtherEntry").join(suffix);
        write_native_assets(&other_entry, "other entry");
        let library = selected_cache.join("obj/Lib/Debug/net10.0/browser-wasm");
        write_native_assets(&library, "library");
        let binaries = selected_cache.join("bin/Game/Debug/net10.0/browser-wasm");
        write_native_assets(&binaries, "binaries");
        let scripts = directory.path().join("assets/scripts/csharp");
        let local_native = scripts.join("obj").join(suffix);
        write_native_assets(&local_native, "local");
        let output = directory.path().join("staged");
        std::fs::create_dir(&output).unwrap();

        stage_relinked_browser_native_assets(&context, &scripts.join("Game.csproj"), &output, "Debug").unwrap();
        for name in ["dotnet.native.wasm", "dotnet.native.js", "dotnet.native.worker.mjs"] {
            assert_eq!(
                std::fs::read_to_string(output.join(name)).unwrap(),
                if testing { "test" } else { "ordinary" },
            );
        }
        let expected_root = dunce::canonicalize(selected_cache.parent().unwrap()).unwrap();
        assert_eq!(
            browser_wasm_cache_argument(&context),
            format!("-p:AcaciaCacheDir={}{MAIN_SEPARATOR}", expected_root.display()),
        );

        let finished = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        receipt(&context, "Debug").record(&context, finished).unwrap();
        prepare_browser_wasm_publish_cache(&context, "Debug", &receipt(&context, "Debug")).unwrap();
        assert!(!selected_cache.join("browser-publish.toml").exists());
        let selected_native = if testing { &test_native } else { &ordinary_native };
        let debug_slices = [selected_native, &other_entry, &library, &binaries];
        for kept in debug_slices {
            assert!(kept.join("dotnet.native.wasm").is_file(), "{}", kept.display());
        }

        prepare_browser_wasm_publish_cache(&context, "Debug", &receipt(&context, "Debug")).unwrap();
        for removed in debug_slices {
            assert!(!removed.exists(), "{}", removed.display());
        }
        for kept in [&other_configuration, other_native, &local_native] {
            assert!(kept.join("dotnet.native.wasm").is_file(), "{}", kept.display());
        }
    }
}

#[test]
fn browser_test_staging_rejects_missing_or_ambiguous_relinked_output() {
    let directory = tempfile::tempdir().unwrap();
    let context = context(directory.path(), true);
    // The error names paths under the context's canonical project directory; on
    // macOS the temporary directory sits behind the /var -> /private/var symlink.
    let cache = acacia_paths::project_cache_dir(&context.project_dir);
    let ordinary = cache.join("client/web/dev");
    let tests = cache.join("tests/web/dev");
    let csproj = context.project_dir.join("assets/scripts/csharp/Game.csproj");
    let suffix = "browser-wasm/wasm/for-publish";
    write_native_assets(
        &ordinary.join("scripts/obj/Game/Debug/net10.0").join(suffix),
        "ordinary",
    );
    write_native_assets(
        &tests.join("project-tests/obj/OtherEntry/Debug/net10.0").join(suffix),
        "other entry",
    );
    let output = directory.path().join("staged");
    std::fs::create_dir(&output).unwrap();
    let error = stage_relinked_browser_native_assets(&context, &csproj, &output, "Debug").unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Web(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::WebBuildError::BrowserWasmRelinkCountMismatch {
                        configuration,
                        candidates,
                    } if configuration == "Debug" && candidates.is_empty()
                )
        ),
        "unexpected error: {error:?}"
    );

    let frameworks =
        ["net10.0", "net11.0"].map(|framework| tests.join("project-tests/obj/Game/Debug").join(framework).join(suffix));
    for native in &frameworks {
        write_native_assets(native, "ambiguous");
    }
    let error = stage_relinked_browser_native_assets(&context, &csproj, &output, "Debug").unwrap_err();
    let expected_candidates = frameworks.map(|native| native.join("dotnet.native.wasm").canonicalize().unwrap());
    assert!(
        matches!(
            error,
            BuildError::Web(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::WebBuildError::BrowserWasmRelinkCountMismatch {
                        configuration,
                        candidates,
                    } if configuration == "Debug" && candidates.as_slice() == expected_candidates
                )
        ),
        "unexpected error: {error:?}"
    );
    assert!(std::fs::read_dir(output).unwrap().next().is_none());
}

#[test]
fn browser_relinked_nonthreaded_runtime_removes_stale_worker() {
    let directory = tempfile::tempdir().unwrap();
    let context = context(directory.path(), false);
    let native = context
        .paths
        .msbuild_dir()
        .join("obj/Game/Debug/net10.0/browser-wasm/wasm/for-publish");
    write_native_assets(&native, "threaded");
    let csproj = directory.path().join("assets/scripts/csharp/Game.csproj");
    let output = directory.path().join("staged");
    std::fs::create_dir(&output).unwrap();
    stage_relinked_browser_native_assets(&context, &csproj, &output, "Debug").unwrap();
    assert!(output.join("dotnet.native.worker.mjs").is_file());
    std::fs::remove_file(native.join("dotnet.native.worker.mjs")).unwrap();
    stage_relinked_browser_native_assets(&context, &csproj, &output, "Debug").unwrap();
    assert!(!output.join("dotnet.native.worker.mjs").exists());
    std::fs::write(output.join("dotnet.runtime.js"), "runtime").unwrap();
    super::super::web_boot::write_dotnet_boot_config(&output, "Game", None).unwrap();
    let boot = std::fs::read_to_string(output.join("dotnet.boot.js")).unwrap();
    assert!(!boot.contains("jsModuleWorker"));
}
