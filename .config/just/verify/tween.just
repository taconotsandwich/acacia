# Full public surface, adapters, lifecycle, scheduling, and native boundary.
[group("tween"), group("general")]
[metadata("id=tween.native", "timeout=1800", "host=unix-desktop", "kind=libtest")]
tween-native:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween --all-features

# Allocation assertions without profiler instrumentation.
[group("tween"), group("general")]
[metadata("id=tween.allocations", "timeout=1200", "host=unix-desktop", "kind=libtest")]
tween-allocations:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween --no-default-features --features dimension-2d,dimension-3d,ffi,audio,camera-2d,camera-3d,material,ui-test-support,test-support --test allocations

# Adapter-capable libraries for the required-native managed acceptance suite.
[group("tween"), group("general")]
[metadata("id=tween.managed-native-ffi", "timeout=1800", "host=unix-desktop")]
tween-managed-native-ffi:
    .config/just/managed-native-ffi --tween-adapters

# Missing native support is a failure; retain machine-readable test evidence.
[group("tween"), group("general")]
[metadata("id=tween.managed", "timeout=600", "host=unix-desktop", "resource=dotnet-output", "kind=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-tween-adapters-ffi")]
tween-managed: tween-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:VSTestNoBuild=false '-p:VSTestTestCaseFilter=FullyQualifiedName~Tween' --logger 'console;verbosity=detailed' --logger 'trx;LogFileName=tween.trx' --results-directory target/acacia-dev/tween-acceptance
