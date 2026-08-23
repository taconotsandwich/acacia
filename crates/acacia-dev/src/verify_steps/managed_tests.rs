const MANAGED_NATIVE_FFI_DIR: &str = "target/acacia-dev/managed-native-ffi";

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
