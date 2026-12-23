# acacia-scripting-build

Build tooling for C# scripts: provisions the exact .NET SDK the repository
pins into a private per-user cache, publishes C# projects through
NativeAOT, and holds the CoreCLR packaging helpers.

Package: none. Zone: tooling.

## Responsibilities

- Owns SDK provisioning: `ensure_pinned_dotnet_sdk` resolves the host's
  archive from `dotnet-sdk.toml`, downloads and verifies it, extracts it
  into a private cache and answers a `DotnetSdk` whose commands see only
  that SDK. `find_pinned_dotnet_sdk` answers the root of a complete install,
  or none, without creating, locking or running anything.
- Owns the NativeAOT publish (`NativeAotBuilder`) and the `acacia-build`
  binary, a thin command line over it (`src/bin/acacia_build.rs`).
- Owns where an engine build writes (`EngineBuildSettings`), the lock that
  guards it (`lock_engine_output_root`) and the MSBuild property escaper
  `msbuild_property_arg`.
- Owns the CoreCLR packaging helpers (`retain_coreclr_runtime_config`, the
  `macos` entitlements), `Acacia.Sdk` local package source resolution,
  workspace packing and content-addressed private `DOTNET_CLI_HOME` NuGet
  configuration (`acacia_sdk`, `DotnetSdk::with_acacia_sdk_source`), and
  `ScriptTestAssembly` staging and Weaver metadata extraction
  (`script_test_assembly`) under the workspace's `WHOLE_ENGINE` lock.

## Layout

| Module | Responsibility |
|---|---|
| `acacia_sdk` | `ACACIA_SDK_PACKAGE_ID`, `ACACIA_SDK_SOURCE_ENV`, `acacia_sdk_nupkg_name`, `resolve_acacia_sdk_source`, `ensure_acacia_sdk_source`, `pack_workspace_acacia_sdk`, content-addressed private NuGet config for `Acacia.Sdk` |
| `script_test_assembly` | `ScriptTestAssemblyPaths`, `ScriptTestAssemblyError`, `script_test_assembly_paths`, `build_script_test_assembly`, `emit_script_test_metadata` |
| `src/dotnet_sdk.rs`, `src/dotnet_sdk/` | `DotnetSdk`, `DotnetSdkError`, `ensure_pinned_dotnet_sdk`, `find_pinned_dotnet_sdk`, `pinned_dotnet_version`, `pinned_global_json`; the child environment; atomic metadata writes; `manifest.rs` parses and checks `dotnet-sdk.toml` against `global.json` and detects the host; `install.rs` holds cache identity, install lookup, install lock, completion marker, hostfxr lookup and version probe; `control.rs` has `DotnetSdkControl`; `workload.rs` installs the `wasm-tools` workload |
| `dotnet_output` | `EngineBuildSettings`, `WHOLE_ENGINE`, `lock_engine_output_root`, `msbuild_property_arg` |
| `metadata_assembly_list` | `read_metadata_assembly_list`, `MetadataAssemblyListError`: the canonical, sorted, deduplicated `.dll` paths of the list an `Acacia.Sdk` entry build writes to `AcaciaMetadataAssemblyList`; the player build, the editor's script build and its managed importer loader read every list through it |
| `nativeaot` | `NativeAotBuilder`, `NativeAotError` |
| `macos`, `src/runtime_config.rs` | `CORECLR_HARDENED_RUNTIME_ENTITLEMENTS`, `coreclr_hardened_runtime_entitlements_xml`; `retain_coreclr_runtime_config` |
| `dotnet-sdk.toml` | The SDK version and one archive URL and SHA-512 per host |

## Key types

- `DotnetSdk`: a provisioned SDK (canonical root, executable, version, host,
  private CLI home). `command_in` builds a command that sees only that SDK:
  its root first on `PATH` and in `DOTNET_ROOT`, with multilevel lookup,
  telemetry, node reuse, shared compilation, the ASP.NET development
  certificate and root overrides off. The private CLI home is both its
  `DOTNET_CLI_HOME` and its `HOME`, so the per-user state .NET and NuGet
  keep under `HOME` stays in the cache, out of the user's home.
- `DotnetSdkControl`: a deadline and a cancellation flag, one budget for
  every wait and step.
- `NativeAotBuilder`: built from a project, the engine output root and the
  package defines, which fix the engine's root; output directory, configuration,
  runtime identifier, `PATH` directories and MSBuild properties follow.
- `EngineBuildSettings`: the defines, editor, browser and NativeAOT flags
  that change what `Acacia.Engine` compiles; `output_root` and
  `msbuild_arguments` derive from it.

## Flow

`ensure_pinned_dotnet_sdk` detects the host and checks the embedded
`dotnet-sdk.toml`: the active schema, an SDK version equal to `global.json`
(which must disable roll-forward and prerelease SDKs), exactly the six supported
hosts, each with its official download URL and a lowercase SHA-512. The install
directory is named by a SHA-256 of the manifest bytes and the host, under
toolchains/dotnet in `AcaciaPaths::cache_dir`. Holding the install lock, it
reuses a root whose marker, executable, SDK anchor and single hostfxr check out;
otherwise it downloads, extracts into a temporary directory, checks, writes the
marker there and renames it into place. Every answer runs `dotnet --version` and
requires the exact pin. `find_pinned_dotnet_sdk` applies the same install check
(`installed_root`) to the same directory and stops there: an absent or partial
install is `None`, and nothing is created, locked or run.

`NativeAotBuilder::build` provisions the SDK, builds the source generator
(found beside or above the project) and runs `dotnet publish` with
`PublishAot` and the NativeAOT engine flags. It finds the library by
assembly name and extension: a static archive for iOS, dll, dylib,
otherwise so. `linux-bionic` adds `DisableUnsupportedError` and
`PublishAotUsingRuntimePack`; other targets on a macOS host get openssl and
brotli directories on `LIBRARY_PATH` for the ILC link.

## Invariants and decisions

1. One SDK, exactly: `global.json` pins the version with roll-forward off,
   `dotnet-sdk.toml` names the same version and the probe must report it.
   Commands run the private executable only.
2. Downloads come only from builds.dotnet.microsoft.com over HTTPS, cap at
   1 GiB, refuse content encodings and fail on a SHA-512 mismatch.
   Extraction takes only confined relative paths, capped at 4 GiB.
3. An install appears whole: the marker is written inside the temporary
   directory before the rename, and an incomplete root is removed before a
   retry. The cache identity hashes the manifest bytes with the host, so a
   changed `dotnet-sdk.toml` or another host selects another directory.
4. `DotnetSdk::write_hostfxr_marker` writes the private hostfxr path beside
   a runtime config as `DOTNET_HOSTFXR_MARKER_FILE`;
   `crates/acacia-script-cs/src/hosting/hostfxr.rs` reads it to load that
   hostfxr. The write is atomic and skipped when the content matches.
5. `DotnetSdk::ensure_wasm_tools` installs the `wasm-tools` workload
   without a manifest update, once per SDK, recorded by a marker written
   under the same lock.
6. `NativeAotBuilder::build` always runs the publish. Whether one can be
   skipped depends on the target, the defines, the MSBuild properties and
   the SDK, so that choice belongs to a caller that knows all of them.
7. `.config/vendor/tools.cmake` reads `dotnet-sdk.toml` line by line for the
   same host archive, so the file keeps one key and quoted value per line.
8. `output_root` places every root inside the engine output root
   `acacia_paths::engine_output_root` names (a checkout's `target`, a snapshot's
   cache directory): one rule, one read of the stamp, and a source with no
   output root is the caller's error, never another root. `dotnet` inside it
   belongs to `WHOLE_ENGINE`, the plain editor build that tests read without
   building; every other value writes under `dotnet/filtered/<key>`, a SHA-256
   of the defines as a set and the flags. Every `dotnet` call into a root, the
   NativeAOT publish and its source generator build included, holds that root's
   `.lock`. `Directory.Build.props` refuses an engine build without a root.
   Packing `Acacia.Sdk` stays checkout-only: `ensure_acacia_sdk_source` answers
   the bundle's feed in an install. The feed keeps its package when a pack holds
   the same entries, since the package's bytes name the private SDK home. The
   `acacia-build` binary builds against `acacia_paths::engine_source_root`.

## Dependencies

- First party: `acacia-scripting-core` (`DOTNET_HOSTFXR_MARKER_FILE`),
  `acacia-process-supervisor` (captured runs, cancellation, file locks),
  `acacia-file-lock`, `acacia-fs`, `acacia-paths`, `acacia-download`
  (streaming download, SHA-512 verification, archive extraction).
- External: `ureq`, `sha2`, `toml`, `serde`, `serde_json`, `clap`, `dunce`,
  `thiserror`.
- Dependents: `acacia-build`, `acacia-dev-bundle`, `acacia-dev-fixtures`,
  `acacia-editor` and `acacia-editor-host`; the tests of `acacia-script-cs`,
  `acacia-runtime`, `acacia-cli`, `acacia-import` and `acacia-test-runner`.

## Testing

- `src/tests/dotnet_sdk/` runs against local fixtures (manifest hosts,
  cache reuse, identities, hostfxr, version checks, workload,
  cancellation); `src/tests/acacia_sdk/` tests SDK feed lookup, packing and
  private NuGet config; `src/tests/dotnet_output/`, `nativeaot/`, `macos/`,
  `metadata_assembly_list/`, `tests/integration/acacia_build_bin.rs`.
- `tests/integration/nativeaot_engine.rs`: `engine_publishes_through_nativeaot`
  (ignored; run by `quality.nativeaot-link` by exact name).
- Steps: `breadth.acacia-scripting-build`, `quality.nativeaot-link`.

## Entry points

- `ensure_pinned_dotnet_sdk`: `acacia-build`, `acacia-editor-host`,
  `acacia-dev-bundle`; `find_pinned_dotnet_sdk`: `acacia-cli` (`doctor`).
- `NativeAotBuilder`: the player build in `acacia-build`; `EngineBuildSettings`
  and the lock: `acacia-build`, `acacia-dev-bundle`, `acacia-editor`.
- The `acacia-build` binary: subcommand native-aot with project, output,
  configuration and rid options.
