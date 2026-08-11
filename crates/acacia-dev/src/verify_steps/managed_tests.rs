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
        vec![
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.NativeFfiRequirementTests.EveryNativeFfiGuard_IsCoveredByTheCentralPolicy",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.NativeFfiRequirementTests.RuntimeAndCapabilityProbes_SucceedWithRequiredExports",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.NativePluginPInvokeTests.LibraryImport_IntoRustPlugin_ReturnsSum",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.PluginErrorTests.GetLastError_AfterFailedPluginCall_ReturnsPluginMessage",
            ),
        ],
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
        vec![
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.NetworkAbiTests.ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.NetworkingIntegrationTests.Browser_DefaultSessionUsesManagedTransportBeforeConnect",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.NetworkingIntegrationTests.Browser_ManagedWebSocketStopAbandonsHangingCloseWithoutWaiting",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.NetworkingIntegrationTests.Browser_NativeOnlyNetworkFactoriesRejectBeforeNativeFfi",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.HttpFoundationTests.Browser_AcaciaHttpPlayExitAbandonsInFlightPublication",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.HttpFoundationTests.Browser_AcaciaHttpPlayExitAbandonsCanceledPublicCompletion",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.HttpFoundationTests.Browser_AcaciaHttpLateCompletionIsDisposedAndCannotReachNextGeneration",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.ManagedServiceStartGateTests.Browser_BeginGenerationWithActiveAdmissionFailsWithoutWaiting",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Engine.Tests.ManagedServiceStartGateTests.Browser_BlockAndWaitWithActiveAdmissionFailsWithoutWaiting",
            ),
        ],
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
        vec![
            DotnetTestIdentity::fact(
                "Acacia.Editor.Tests.EditorApiSurfaceTests.PublicStaticEditorFacade_IsBridgeCallable",
            ),
            DotnetTestIdentity::theory(
                "Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RequiresExactNativeImporterDescriptorMetadata",
                vec![
                    r#"Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RequiresExactNativeImporterDescriptorMetadata(algorithmVersion: "v1", package: "acacia-core", stage: "later", expectedMessage: "unsupported asset importer stage 'later'")"#,
                    r#"Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RequiresExactNativeImporterDescriptorMetadata(algorithmVersion: "v1", package: null, stage: "source", expectedMessage: "missing string field 'package'")"#,
                    r#"Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RequiresExactNativeImporterDescriptorMetadata(algorithmVersion: null, package: "acacia-core", stage: "source", expectedMessage: "missing string field 'algorithmVersion'")"#,
                ],
            ),
            DotnetTestIdentity::theory(
                "Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RejectsNonCanonicalResponseEnvelopes",
                vec![
                    r#"Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RejectsNonCanonicalResponseEnvelopes(responseJson: "{\"value\":null,\"message\":\"\",\"refreshHints\":"···)"#,
                    r#"Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RejectsNonCanonicalResponseEnvelopes(responseJson: "{\"value\":null,\"error\":null,\"message\":\"\"}")"#,
                    r#"Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RejectsNonCanonicalResponseEnvelopes(responseJson: "{\"value\":{\"String\":\"x\"},\"error\":null,\"mes"···)"#,
                    r#"Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RejectsNonCanonicalResponseEnvelopes(responseJson: "{\"value\":null,\"error\":null,\"message\":\"\",\""···)"#,
                    r#"Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RejectsNonCanonicalResponseEnvelopes(responseJson: "{\"value\":null,\"error\":null,\"refreshHints\":[]"···)"#,
                    r#"Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHost_RejectsNonCanonicalResponseEnvelopes(responseJson: "{\"error\":null,\"message\":\"\",\"refreshHints\":"···)"#,
                ],
            ),
            DotnetTestIdentity::fact(
                "Acacia.Editor.Tests.EditorApiSurfaceTests.EditorHostBridge_CoversPublicStaticEditorFacade",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Editor.Tests.EditorApiSurfaceTests.NativeEditorHostTransport_LoadsBuiltEditorHostLibrary",
            ),
        ],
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
        vec![
            DotnetTestIdentity::theory(
                "Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_accepts_only_qualified_success",
                vec![
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_accepts_only_qualified_success(setting: null)"#,
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_accepts_only_qualified_success(setting: "0")"#,
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_accepts_only_qualified_success(setting: "1")"#,
                ],
            ),
            DotnetTestIdentity::theory(
                "Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_rejects_invalid_values_before_probe",
                vec![
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_rejects_invalid_values_before_probe(setting: " 1")"#,
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_rejects_invalid_values_before_probe(setting: "true")"#,
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_rejects_invalid_values_before_probe(setting: "1 ")"#,
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_rejects_invalid_values_before_probe(setting: "")"#,
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_policy_rejects_invalid_values_before_probe(setting: "01")"#,
                ],
            ),
            DotnetTestIdentity::theory(
                "Acacia.Weaver.Tests.WeaverTests.IlVerify_optional_policy_returns_null_when_tool_is_unavailable",
                vec![
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_optional_policy_returns_null_when_tool_is_unavailable(setting: null)"#,
                    r#"Acacia.Weaver.Tests.WeaverTests.IlVerify_optional_policy_returns_null_when_tool_is_unavailable(setting: "0")"#,
                ],
            ),
            DotnetTestIdentity::fact(
                "Acacia.Weaver.Tests.WeaverTests.IlVerify_required_policy_reports_missing_tool_and_manifest",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Weaver.Tests.WeaverTests.IlVerify_result_parser_preserves_errors_and_rejects_tool_failure",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Weaver.Tests.WeaverTests.IlVerify_manifest_pins_the_qualified_tool",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Weaver.Tests.WeaverTests.Woven_assembly_introduces_no_new_ilverify_errors",
            ),
            DotnetTestIdentity::fact(
                "Acacia.Weaver.Tests.WeaverTests.Import_woven_assembly_introduces_no_new_ilverify_errors",
            ),
        ],
    )
    .with_env("ACACIA_REQUIRE_ILVERIFY", "1")
    .with_env("DOTNET_CLI_UI_LANGUAGE", "en-US")
    .with_timeout(Duration::from_secs(300))
}
