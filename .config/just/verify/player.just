# native packed Player conformance
[group("test-framework"), group("dev-support-environment")]
[metadata("id=player.project-tests-native", "timeout=7200", "host=dev-support-environment", "resource=project-play-build", "kind=libtest")]
[env("CARGO_INCREMENTAL", "0")]
player-project-tests-native:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration player_project::native_cases_execute_in_the_packaged_player_with_packed_assets -- --ignored --test-threads=1 --exact

# managed packed CoreCLR Player conformance
[group("test-framework"), group("dev-support-environment")]
[metadata("id=player.project-tests-coreclr", "timeout=7200", "host=dev-support-environment", "resource=dotnet-output,project-play-build", "kind=libtest")]
[env("CARGO_INCREMENTAL", "0")]
player-project-tests-coreclr:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_player_project::managed_cases_execute_in_the_packaged_player_with_packed_assets -- --ignored --test-threads=1 --exact

# managed packed NativeAOT Player conformance
[group("test-framework"), group("dev-support-environment")]
[metadata("id=player.project-tests-nativeaot", "timeout=7200", "host=dev-support-environment", "resource=dotnet-output,project-play-build", "kind=libtest")]
[env("CARGO_INCREMENTAL", "0")]
player-project-tests-nativeaot:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_player_project::managed_cases_execute_in_the_nativeaot_player_with_packed_assets -- --ignored --test-threads=1 --exact
