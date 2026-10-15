"""Validate the build identity before applying local tween performance budgets."""
import hashlib
import json
from pathlib import Path
import platform
import tomllib


def reference_environment(environment, build):
    expected = build["environment"]
    forbidden = {
        "CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS", "CARGO_BUILD_RUSTDOCFLAGS",
        "CARGO_BUILD_RUSTC", "CARGO_BUILD_RUSTC_WRAPPER",
        "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER", "RUSTC", "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER", "RUSTC_BOOTSTRAP", "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_ENCODED_RUSTDOCFLAGS", "RUSTDOCFLAGS", "RUSTDOC",
        "DOTNET_AdditionalDeps", "DOTNET_SharedStore", "DOTNET_STARTUP_HOOKS",
        "DOTNET_TieredCompilation", "DOTNET_TieredPGO", "DOTNET_ReadyToRun",
        "DOTNET_JitMinOpts", "DOTNET_GCHeapHardLimit", "DOTNET_GCServer",
        "MSBuildSDKsPath", "MSBuildExtensionsPath", "CustomBeforeMicrosoftCommonTargets",
        "CustomAfterMicrosoftCommonTargets", "DirectoryBuildPropsPath",
        "DirectoryBuildTargetsPath", "RuntimeIdentifier", "RuntimeIdentifiers",
        "TargetFramework", "TargetFrameworks", "PlatformTarget", "DefineConstants",
        "Optimize", "DebugType", "Configuration",
    }
    errors = []
    for key, value in environment.items():
        if key == "CARGO_ENCODED_RUSTFLAGS":
            errors.append(f"{key} takes precedence over the reference RUSTFLAGS, even when empty")
            continue
        if not value:
            continue
        profile = key.startswith(("CARGO_PROFILE_DEV_", "CARGO_PROFILE_TEST_"))
        target = key.startswith("CARGO_TARGET_") and key.endswith(("_RUSTFLAGS", "_RUNNER", "_LINKER"))
        dotnet = key.upper().startswith("DOTNET_") and not (
            key.startswith(("DOTNET_CLI_", "DOTNET_ROOT")) or key in (
                "DOTNET_HOST_PATH", "DOTNET_NOLOGO", "DOTNET_SKIP_FIRST_TIME_EXPERIENCE"))
        if key in expected:
            if value != expected[key]:
                errors.append(f"{key}={value!r}; reference requires {expected[key]!r}")
        elif profile or target or dotnet or key in forbidden or key.upper().startswith("COMPLUS_"):
            errors.append(f"{key} is not supported by the reference configuration")
    if errors:
        raise ValueError("non-reference environment: " + "; ".join(errors))
    return environment | expected


def cargo_configs(root, environment):
    home = Path(environment.get("CARGO_HOME", Path.home() / ".cargo"))
    directories = [parent / ".cargo" for parent in [root, *root.parents]] + [home]
    return list(dict.fromkeys(path.resolve() for directory in directories
                             for path in [directory / "config", directory / "config.toml"]
                             if path.is_file()))


def validate_cargo_config(config, reference_build):
    # RUSTFLAGS is pinned by the runner and takes precedence over these flags.
    # Reject profile overrides and alternate compilers/targets from ancestor or
    # user Cargo configuration, which would otherwise escape env validation.
    if "profile" in config or "include" in config or "unstable" in config:
        raise ValueError("Cargo profile/include/unstable overrides are non-reference")
    configured_env = {key: value.get("value", "") if isinstance(value, dict) else value
                      for key, value in config.get("env", {}).items()}
    reference_environment(configured_env, reference_build)
    build = config.get("build", {})
    allowed_build = {"jobs", "target-dir", "build-dir", "incremental", "rustflags", "rustdocflags"}
    if set(build) - allowed_build:
        raise ValueError("Cargo build overrides are non-reference")
    for target, options in config.get("target", {}).items():
        if target == reference_build["host"] or target.startswith("cfg("):
            if set(options) - {"rustflags", "rustdocflags"}:
                raise ValueError(f"Cargo target overrides for {target} are non-reference")


def validate_reference(root, environment, reference, rust, sdk, cpu):
    build = reference["build"]
    validated = reference_environment(environment, build)
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise ValueError("latency budgets require Linux x86_64")
    if reference["cpu"] not in cpu:
        raise ValueError("latency budgets require their recorded reference CPU")
    rust_fields = dict(line.split(": ", 1) for line in rust.splitlines() if ": " in line)
    if rust_fields.get("host") != build["host"] or rust_fields.get("commit-hash") != build["rust_commit"]:
        raise ValueError("Rust compiler/host differs from the reference configuration")
    if sdk != build["dotnet_sdk"]:
        raise ValueError(".NET SDK differs from the reference configuration")
    manifest = tomllib.loads((root / "Cargo.toml").read_text())
    profiles = {key: value for key, value in manifest.get("profile", {}).items()
                if key in ("dev", "test")}
    if profiles != build["cargo_profiles"]:
        raise ValueError("workspace Cargo profiles differ from the reference configuration")
    configs = {}
    for path in cargo_configs(root, environment):
        content = path.read_bytes()
        validate_cargo_config(tomllib.loads(content.decode()), build)
        configs[str(path)] = hashlib.sha256(content).hexdigest()
    identity = hashlib.sha256(json.dumps(build, sort_keys=True).encode()).hexdigest()
    return validated, {"identity": identity, "build": build, "cargo_configs": configs}
