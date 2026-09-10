const MANAGED_NATIVE_FFI_DIR: &str = "target/acacia-dev/managed-native-ffi";
const EDITOR_DECLARATIONS_DOTNET_DIR: &str =
    "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug";
const EDITOR_DECLARATIONS_ASSEMBLY: &str =
    "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.dll";
const EDITOR_DECLARATIONS_ENGINE: &str =
    "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Engine.dll";
const EDITOR_DECLARATIONS_RUNTIME_CONFIG: &str =
    "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.runtimeconfig.json";

fn editor_managed_declarations_step() -> Step {
    Step::command(
        "editor.managed-declarations",
        "managed editor declaration fixture",
        "dotnet",
        vec![
            "build",
            "dotnet/Acacia/Editor/Acacia.Editor.csproj",
            "--nologo",
            "--artifacts-path",
            "target/acacia-dev/editor-declarations",
            "-p:AcaciaEditor=true",
        ],
    )
    .with_artifact_evidence()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_env("DOTNET_CLI_UI_LANGUAGE", "en-US")
    .producing_workspace_artifact(EDITOR_DECLARATIONS_ASSEMBLY)
    .producing_workspace_artifact(EDITOR_DECLARATIONS_ENGINE)
    .producing_workspace_artifact(EDITOR_DECLARATIONS_RUNTIME_CONFIG)
    .with_timeout(Duration::from_secs(600))
}

fn editor_declaration_reload_step() -> Step {
    const FILTER: &str = "background_work::builds::tests::declaration_reload::";
    libtest_step(
        "editor.declaration-reload",
        "Native and managed declaration rebuild completion",
        vec![
            "test",
            "--locked",
            "-p",
            "acacia-editor-shell",
            "--bin",
            "acacia-editor-shell",
            "--features",
            "import-worker-fixtures",
            FILTER,
            "--",
            "--ignored",
            "--test-threads=1",
        ],
        LibtestSelection::new(Some(FILTER), false, true),
        vec![LibtestSuite::new(
            "acacia-editor-shell",
            CargoTestTarget::Bin("acacia-editor-shell"),
        )
        .unix_only()],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
    .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
    .with_workspace_env("ACACIA_PLAY_CHILD_PATH", PLAY_CHILD_FIXTURE)
    .requiring_workspace_executable(PLAY_CHILD_FIXTURE)
    .with_workspace_env("ACACIA_EDITOR_DOTNET_DIR", EDITOR_DECLARATIONS_DOTNET_DIR)
    .requiring_workspace_artifact(EDITOR_DECLARATIONS_ASSEMBLY)
    .requiring_workspace_artifact(EDITOR_DECLARATIONS_ENGINE)
    .requiring_workspace_artifact(EDITOR_DECLARATIONS_RUNTIME_CONFIG)
    .using_exclusive_resource(StepResource::DotnetOutput)
    .using_exclusive_resource(StepResource::ProjectPlayBuild)
    .using_exclusive_resource(StepResource::Gpu)
    .without_env("ACACIA_ENGINE_DIR")
    .with_env("RUST_TEST_THREADS", "1")
    .with_env("ACACIA_GPU_TEST_ADAPTER", host_gpu_adapter_class())
    .no_cache()
    .with_timeout(Duration::from_secs(3600))
}

fn managed_native_ffi_step() -> Step {
    Step::command(
        "fast.managed-native-ffi",
        "managed native FFI libraries",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "managed-native-ffi"],
    )
    .with_artifact_evidence()
    .producing_workspace_artifact(MANAGED_HTTP_LIBRARY)
    .producing_workspace_artifact(MANAGED_NET_LIBRARY)
    .producing_workspace_artifact(MANAGED_RUNTIME_LIBRARY)
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(1_800))
}

fn dotnet_engine_test_step() -> Step {
    dotnet_test_step(
        "fast.dotnet-engine-tests",
        "C# Engine tests",
        "Acacia.Engine.Tests",
        DotnetTestCommand::new(
            "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
            None,
            None,
            Vec::new(),
            DotnetTrxArtifact::new(
                "target/acacia-dev/dotnet-test-results/fast.dotnet-engine-tests",
                "target/acacia-dev/dotnet-test-results/fast.dotnet-engine-tests/results.trx",
            ),
        ),
    )
    .with_env("ACACIA_REQUIRE_NATIVE_FFI", "1")
    .with_env("DOTNET_CLI_UI_LANGUAGE", "en-US")
    .with_workspace_env("AcaciaWorkspaceTargetDir", MANAGED_NATIVE_FFI_DIR)
    .requiring_workspace_artifact(MANAGED_HTTP_LIBRARY)
    .requiring_workspace_artifact(MANAGED_NET_LIBRARY)
    .requiring_workspace_artifact(MANAGED_RUNTIME_LIBRARY)
    .with_timeout(Duration::from_secs(300))
}

fn dotnet_browser_network_test_step() -> Step {
    dotnet_test_step(
        "fast.dotnet-browser-network-tests",
        "C# Engine browser network contract tests",
        "Acacia.Engine.Tests",
        DotnetTestCommand::new(
            "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
            Some(
                "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
            ),
            Some("target/acacia-dev/managed-browser-network-contract"),
            vec![
                "-p:AcaciaBrowser=true",
                "-p:AcaciaSkipNativeBuild=true",
                "-p:SkipCargoBuildForTests=true",
            ],
            DotnetTrxArtifact::new(
                "target/acacia-dev/dotnet-test-results/fast.dotnet-browser-network-tests",
                "target/acacia-dev/dotnet-test-results/fast.dotnet-browser-network-tests/results.trx",
            ),
        ),
    )
    .with_env("DOTNET_CLI_UI_LANGUAGE", "en-US")
    .with_workspace_env("AcaciaWorkspaceTargetDir", MANAGED_NATIVE_FFI_DIR)
    .requiring_workspace_artifact(MANAGED_HTTP_LIBRARY)
    .requiring_workspace_artifact(MANAGED_NET_LIBRARY)
    .requiring_workspace_artifact(MANAGED_RUNTIME_LIBRARY)
    .with_timeout(Duration::from_secs(300))
}

fn dotnet_editor_test_step() -> Step {
    dotnet_test_step(
        "fast.dotnet-editor-tests",
        "C# Editor tests",
        "Acacia.Editor.Tests",
        DotnetTestCommand::new(
            "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
            None,
            None,
            Vec::new(),
            DotnetTrxArtifact::new(
                "target/acacia-dev/dotnet-test-results/fast.dotnet-editor-tests",
                "target/acacia-dev/dotnet-test-results/fast.dotnet-editor-tests/results.trx",
            ),
        ),
    )
    .with_env("DOTNET_CLI_UI_LANGUAGE", "en-US")
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(900))
}

fn dotnet_weaver_test_step() -> Step {
    dotnet_test_step(
        "fast.dotnet-weaver-tests",
        "C# Weaver tests",
        "WeaverTests",
        DotnetTestCommand::new(
            "dotnet/Acacia/Weaver/Tests/WeaverTests.csproj",
            None,
            None,
            Vec::new(),
            DotnetTrxArtifact::new(
                "target/acacia-dev/dotnet-test-results/fast.dotnet-weaver-tests",
                "target/acacia-dev/dotnet-test-results/fast.dotnet-weaver-tests/results.trx",
            ),
        ),
    )
    .with_env("ACACIA_REQUIRE_ILVERIFY", "1")
    .with_env("DOTNET_CLI_UI_LANGUAGE", "en-US")
    .with_timeout(Duration::from_secs(300))
}

fn dotnet_testing_test_step() -> Step {
    dotnet_test_step(
        "fast.dotnet-testing-tests",
        "C# project testing SDK, static registration, and engine awaiters",
        "Acacia.Testing.Tests",
        DotnetTestCommand::new(
            "dotnet/Acacia/Testing/Tests/Acacia.Testing.Tests.csproj",
            None,
            Some("target/acacia-dev/managed-testing"),
            vec!["-p:AcaciaEditor=true"],
            DotnetTrxArtifact::new(
                "target/acacia-dev/dotnet-test-results/fast.dotnet-testing-tests",
                "target/acacia-dev/dotnet-test-results/fast.dotnet-testing-tests/results.trx",
            ),
        ),
    )
    .with_env("DOTNET_CLI_UI_LANGUAGE", "en-US")
    .with_timeout(Duration::from_secs(300))
}
