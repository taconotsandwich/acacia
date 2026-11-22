# native packed Player conformance
[private]
[group("test-framework"), group("dev-only-host")]
[metadata("id=player.project-tests-native", "timeout=7200", "host=dev-only-host", "resource=project-play-build", "kind=libtest")]
[env("CARGO_INCREMENTAL", "0")]
player-project-tests-native:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration player_project::native_cases_execute_in_the_packaged_player_with_packed_assets -- --ignored --exact

# managed packed CoreCLR Player conformance
[private]
[group("test-framework"), group("dev-only-host")]
[metadata("id=player.project-tests-coreclr", "timeout=7200", "host=dev-only-host", "resource=dotnet-output,project-play-build", "kind=libtest", "needs=dotnet")]
[env("CARGO_INCREMENTAL", "0")]
player-project-tests-coreclr:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_player_project::managed_cases_execute_in_the_packaged_player_with_packed_assets -- --ignored --exact

# managed packed NativeAOT Player conformance
[private]
[group("test-framework"), group("dev-only-host")]
[metadata("id=player.project-tests-nativeaot", "timeout=7200", "host=dev-only-host", "resource=dotnet-output,project-play-build", "kind=libtest", "needs=dotnet")]
[env("CARGO_INCREMENTAL", "0")]
player-project-tests-nativeaot:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_player_project::managed_cases_execute_in_the_nativeaot_player_with_packed_assets -- --ignored --exact

# packed CoreCLR Player audio parity
[private]
[group("test-framework"), group("dev-only-host")]
[metadata("id=player.project-tests-audio-coreclr", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
player-project-tests-audio-coreclr:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration audio_project::managed::packaged_coreclr_audio_preserves_native_and_managed_behavior -- --ignored --exact

# packed NativeAOT Player audio parity
[private]
[group("test-framework"), group("dev-only-host")]
[metadata("id=player.project-tests-audio-nativeaot", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
player-project-tests-audio-nativeaot:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration audio_project::managed::packaged_nativeaot_audio_preserves_native_and_managed_behavior -- --ignored --exact
