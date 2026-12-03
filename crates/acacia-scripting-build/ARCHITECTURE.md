# acacia-scripting-build

Build tooling for C# scripts: provisions the exact .NET SDK the repository
pins into a private per-user cache, publishes C# projects through
NativeAOT, and holds the CoreCLR packaging helpers.

Package: none. Zone: tooling.

## Responsibilities

- Owns SDK provisioning: `ensure_pinned_dotnet_sdk` resolves the host's
  archive from `dotnet-sdk.toml`, downloads and verifies it, extracts it
  into a private cache and answers a `DotnetSdk` whose commands see only
  that SDK.
- Owns the NativeAOT publish (`NativeAotBuilder`) and the `acacia-build`
  binary, a thin command line over it (`src/bin/acacia_build.rs`).
- Owns the CoreCLR packaging helpers: `retain_coreclr_runtime_config`
  and the hardened-runtime entitlements in `macos`.

## Layout

| Module | Responsibility |
|---|---|
| `src/dotnet_sdk.rs` | `DotnetSdk`, `DotnetSdkError`, `ensure_pinned_dotnet_sdk`, `pinned_dotnet_version`, `pinned_global_json`; the child environment; atomic metadata writes |
| `src/dotnet_sdk/manifest.rs` | Parses and checks `dotnet-sdk.toml` against `global.json`; host detection; acceptance manifests |
| `src/dotnet_sdk/download.rs`, `src/dotnet_sdk/download_transport.rs` | Download with size, idle and total limits; SHA-512 while streaming |
| `src/dotnet_sdk/archive.rs` | tar.gz and zip extraction confined to the install directory, with an expanded-size cap |
| `src/dotnet_sdk/install.rs` | Cache identity, install lock, completion marker, hostfxr lookup, version probe |
| `src/dotnet_sdk/control.rs`, `src/dotnet_sdk/workload.rs` | `DotnetSdkControl`; the `wasm-tools` workload install |
| `nativeaot` | `NativeAotBuilder`, `NativeAotError` |
| `manifest` | `CSharpManifest`: source hashes for incremental builds |
| `macos` | `CORECLR_HARDENED_RUNTIME_ENTITLEMENTS`, `coreclr_hardened_runtime_entitlements_xml` |
| `src/runtime_config.rs` | `retain_coreclr_runtime_config` |
| `dotnet-sdk.toml` | The SDK version and one archive URL and SHA-512 per host |

## Key types

- `DotnetSdk`: a provisioned SDK: canonical root, executable, version,
  host and private CLI home. `command_in` builds a command that runs that
  executable with its root first on `PATH` and in `DOTNET_ROOT`,
  multilevel lookup, telemetry, MSBuild node reuse and shared compilation
  off, and the `DOTNET_ROOT_X64`-style and `MSBuildSDKsPath` overrides
  removed.
- `DotnetSdkControl`: a deadline and a cancellation flag, one budget for
  lock waits, download, extraction, the version probe and workloads.
- `NativeAotBuilder`: project, output directory, configuration, runtime
  identifier (detected for the host by default), extra `PATH`
  directories and MSBuild properties; `build` returns the published
  library.
- `CSharpManifest`: a hash of every .cs and .csproj file under a project,
  outside `PROJECT_MACHINE_LOCAL_DIR`, kept in the project cache
  directory (`project_cache_dir`).

## Flow

`ensure_pinned_dotnet_sdk` detects the host and checks the embedded
`dotnet-sdk.toml`: schema 1, a version equal to `global.json` (which must
disable roll-forward and prerelease SDKs), exactly the six supported
hosts, each with its official download URL and a lowercase SHA-512. The
install directory is named by a SHA-256 of the manifest bytes and the
host, under toolchains/dotnet in `AcaciaPaths::cache_dir`. Holding the
install lock, it reuses a root whose completion marker, executable, SDK
anchor and single hostfxr check out; otherwise it downloads to a
temporary file, extracts into a temporary directory, checks the result,
writes the marker there and renames the directory into place. Every
answer runs `dotnet --version` and requires the exact pin.

`NativeAotBuilder::build` provisions the SDK, builds the source generator
(`dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj`, found
beside or above the project) and runs `dotnet publish` with `PublishAot`,
`AcaciaNativeAot` and `AcaciaUsePrebuiltSourceGenerator`. It finds the
library by assembly name and the target's extension: a static archive
for iOS, dll, dylib, otherwise so. `linux-bionic` targets add
`DisableUnsupportedError` and `PublishAotUsingRuntimePack`; other targets
on a macOS host get openssl and brotli directories on `LIBRARY_PATH` for
the ILC link.

## Invariants and decisions

1. One SDK, exactly: `global.json` pins the version with roll-forward
   off, `dotnet-sdk.toml` must name the same version, and the probe must
   report it. Commands run the private executable only.
2. Official downloads come only from builds.dotnet.microsoft.com over
   HTTPS, are capped at 1 GiB, refuse a content encoding other than
   identity and fail on a SHA-512 mismatch. Extraction accepts only
   confined relative paths and caps the expanded size at 4 GiB.
3. An install appears whole: the marker is written inside the temporary
   directory before the rename, and an incomplete root is removed before
   a retry.
4. The cache identity hashes the manifest bytes with the host, so a
   changed `dotnet-sdk.toml` or another host selects another directory.
5. `DotnetSdk::write_hostfxr_marker` writes the private hostfxr path
   beside a runtime config as `DOTNET_HOSTFXR_MARKER_FILE`;
   `crates/acacia-script-cs/src/hosting/hostfxr.rs` reads it to load that
   hostfxr. The write is atomic and skipped when the content matches.
6. `DotnetSdk::ensure_wasm_tools` installs the `wasm-tools` workload
   without a manifest update, once per SDK, recorded by a marker written
   under the same lock.
7. `build_incremental` skips the publish only when `CSharpManifest`
   finds no change, and saves the hashes only after a successful build.
8. `.config/vendor/tools.cmake` reads `dotnet-sdk.toml` line by line for
   the same host archive, so the file keeps one key and quoted value per
   line.

## Dependencies

- First party: `acacia-scripting-core` (`DOTNET_HOSTFXR_MARKER_FILE`),
  `acacia-process-supervisor` (captured runs, cancellation, file locks),
  `acacia-file-lock`, `acacia-fs`, `acacia-paths`.
- External: `ureq`, `sha2`, `flate2`, `tar`, `zip`, `toml`, `serde`,
  `serde_json`, `clap`, `dunce`, `thiserror`.
- Dependents: `acacia-build`, `acacia-dev-bundle`, `acacia-dev-fixtures`,
  `acacia-editor` and `acacia-editor-host`; the tests of `acacia-script-cs`,
  `acacia-runtime`, `acacia-cli`, `acacia-acceptance`, `acacia-import`
  and `acacia-test-runner`.

## Features

- `dotnet-sdk-acceptance`: `ensure_pinned_dotnet_sdk` takes its manifest
  and cache from `ACACIA_ACCEPTANCE_DOTNET_SDK_SPEC` and
  `ACACIA_ACCEPTANCE_DOTNET_SDK_CACHE` (both or neither) and accepts
  loopback HTTP URLs. `acacia-build` and `acacia-editor` forward it, and
  `acacia-cli` through `acacia-build`.

## Testing

- `src/tests/dotnet_sdk/` runs against local fixtures: every host in the
  embedded manifest, host detection, confined tar.gz and zip extraction,
  cache reuse without network, distinct identities, exact hostfxr and
  version checks, the workload. `src/tests/dotnet_sdk/download_control.rs`
  serves slow and stalled downloads over loopback;
  `src/tests/dotnet_sdk/cancellation.rs` covers deadlines and cancellation on
  the locks and the version probe.
- `src/tests/nativeaot/`, `src/tests/manifest/`, `src/tests/macos/`.
- `tests/integration/nativeaot_engine.rs`:
  `engine_publishes_through_nativeaot`, ignored by default, publishes
  `dotnet/Acacia/Engine/Acacia.Engine.csproj` through ILC and reports
  ILC, link and publish diagnostics on failure.
- Steps: `breadth.acacia-scripting-build`; `quality.nativeaot-link` runs
  that ignored test by exact name, so renaming it breaks the step.

## Entry points

- `ensure_pinned_dotnet_sdk`, called by `crates/acacia-build/src/build.rs`,
  `crates/acacia-editor-host/src/managed_editor.rs` and
  `crates/acacia-dev-bundle/src/dev_bundle/dotnet.rs`.
- `NativeAotBuilder`, used by the player build
  (`crates/acacia-build/src/build/managed.rs`).
- The `acacia-build` binary: subcommand native-aot with project, output,
  configuration and rid options.
