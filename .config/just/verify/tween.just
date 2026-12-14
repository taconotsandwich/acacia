# Core public surface, lifecycle, scheduling, and native boundary.
[private, group("tween"), group("general")]
[metadata("id=tween.native", "timeout=1800", "host=per-host", "kind=libtest")]
tween-native:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween --no-default-features --features dimension-2d,dimension-3d,script-bridge,profiler,measurement --no-fail-fast -- --include-ignored

# Audio adapter lifecycle and native bridge errors.
[private, group("tween"), group("general")]
[metadata("id=tween.native-audio", "timeout=1800", "host=per-host", "kind=libtest", "packages=acacia-audio")]
tween-native-audio:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween-ffi --no-default-features --features audio --test integration -- audio::

# Material parameter lifecycle and allocation contracts.
[private, group("tween"), group("general")]
[metadata("id=tween.native-material", "timeout=1800", "host=per-host", "kind=libtest", "packages=acacia-rendering3d")]
tween-native-material:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween --no-default-features --features material --test material_targets

# HDR values through the material vector adapter.
[private, group("tween"), group("general")]
[metadata("id=tween.native-material-color", "timeout=1800", "host=per-host", "kind=libtest", "packages=acacia-rendering3d")]
tween-native-material-color:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween --no-default-features --features material --test integration -- colors::hdr_material_vectors_preserve_values_above_one --exact

# UI property and image adapter lifecycle and allocation contracts.
[private, group("tween"), group("general")]
[metadata("id=tween.native-ui", "timeout=1800", "host=per-host", "kind=libtest", "packages=acacia-ui")]
tween-native-ui:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween --no-default-features --features ui,test-fixtures --test ui_targets --test ui_image_targets --no-fail-fast

# Allocation assertions without profiler instrumentation.
[private, group("tween"), group("general")]
[metadata("id=tween.allocations", "timeout=1200", "host=per-host", "kind=libtest")]
tween-allocations:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween-ffi --no-default-features --features dimension-2d,dimension-3d,measurement --test integration -- --include-ignored

# Allocation assertions for the audio adapter.
[private, group("tween"), group("general")]
[metadata("id=tween.allocations-audio", "timeout=1200", "host=per-host", "kind=libtest", "packages=acacia-audio")]
tween-allocations-audio:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween --no-default-features --features audio,script-bridge --test allocations --test integration --no-fail-fast -- audio

# 2D camera adapter target sampling, completion, and allocation contracts.
[private, group("tween"), group("general")]
[metadata("id=tween.camera-2d", "timeout=1200", "host=per-host", "kind=libtest", "packages=acacia-rendering2d")]
tween-camera-2d:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween --no-default-features --features camera-2d --test integration --test camera_allocations --no-fail-fast -- camera_targets:: camera2d_adapter_sampling_and_completion_allocate_nothing

# 3D camera adapter target sampling, completion, and allocation contracts.
[private, group("tween"), group("general")]
[metadata("id=tween.camera-3d", "timeout=1200", "host=per-host", "kind=libtest", "packages=acacia-rendering3d")]
tween-camera-3d:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-tween --no-default-features --features camera-3d --test integration --test camera_allocations --no-fail-fast -- camera_targets:: camera3d_adapter_sampling_and_completion_allocate_nothing

# Native libraries with the tween adapters, which tween.managed requires.
[private, group("tween"), group("general")]
[metadata("id=tween.managed-native-ffi", "timeout=1800", "host=per-host")]
tween-managed-native-ffi:
    .config/just/managed-native-ffi --tween-adapters

# Missing native support is a failure; retain machine-readable test evidence.
[private, group("tween"), group("general")]
[metadata("id=tween.managed", "timeout=600", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-tween-adapters-ffi")]
tween-managed: tween-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:VSTestNoBuild=false '-p:VSTestTestCaseFilter=FullyQualifiedName~Tween' --logger 'console;verbosity=detailed' --logger 'trx;LogFileName=tween.trx' --results-directory target/acacia-dev/tween-acceptance
