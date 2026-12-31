# acacia-scripting-build

Build tooling for C# scripts: answers the exact .NET SDK the repository
pins, from the engine install or a private cache, publishes C# projects
through NativeAOT, and holds the CoreCLR packaging helpers.

Package: none. Zone: tooling.

## Responsibilities

- Owns SDK provisioning: `ensure_pinned_dotnet_sdk` answers a `DotnetSdk` whose
  commands see only that SDK: the one an engine install ships, or the host's
  archive from `dotnet-sdk.toml`, downloaded, verified and extracted into a
  private cache. `find_pinned_dotnet_sdk` answers the root of a complete SDK, or
  none, without creating, locking or running anything.
- Owns the NativeAOT publish (`NativeAotBuilder`) and the `acacia-build`
  binary, a thin command line over it (`src/bin/acacia_build.rs`).
- Owns where an engine build writes (`EngineBuildSettings`), the lock that
  guards it (`lock_engine_output_root`) and the MSBuild property escaper
  `msbuild_property_arg`.
- Owns the CoreCLR packaging helpers (`retain_coreclr_runtime_config`, the `macos` entitlements),
  `Acacia.Sdk` local package source resolution, workspace packing, the generated NuGet configuration
  of a content-addressed private `DOTNET_CLI_HOME` and of a project's root (`acacia_sdk`,
  `DotnetSdk::with_acacia_sdk_source`, `DotnetSdk::with_project_acacia_sdk_source`), and
  `ScriptTestAssembly` staging and Weaver metadata extraction (`script_test_assembly`) under the
  workspace's `WHOLE_ENGINE` lock.

## Layout

| Module | Responsibility |
|---|---|
| `acacia_sdk` | `ACACIA_SDK_PACKAGE_ID`, `ACACIA_SDK_SOURCE_ENV`, `acacia_sdk_nupkg_name`, `resolve_acacia_sdk_source`, `ensure_acacia_sdk_source`, `pack_workspace_acacia_sdk`, `AuthoredNugetConfig`, the generated NuGet config of the private SDK home and of a project's root |
| `script_test_assembly` | `ScriptTestAssemblyPaths`, `ScriptTestAssemblyError`, `script_test_assembly_paths`, `build_script_test_assembly`, `emit_script_test_metadata` |
| `src/dotnet_sdk.rs`, `src/dotnet_sdk/` | `DotnetSdk`, `DotnetSdkError`, `ensure_pinned_dotnet_sdk`, `find_pinned_dotnet_sdk`, `pinned_dotnet_version`, `pinned_global_json`; the child environment; atomic metadata writes; `manifest.rs` parses and checks `dotnet-sdk.toml` against `global.json` and detects the host; `install.rs` holds the check of a shipped SDK, cache identity, install lookup, install lock, completion marker, hostfxr lookup and version probe; `control.rs` has `DotnetSdkControl`; `workload.rs` makes the copy of an SDK with the `wasm-tools` workload |
| `dotnet_output` | `EngineBuildSettings`, `WHOLE_ENGINE`, `lock_engine_output_root`, `msbuild_property_arg` |
| `metadata_assembly_list` | `read_metadata_assembly_list`, `MetadataAssemblyListError`: the canonical, sorted, deduplicated `.dll` paths of the list an `Acacia.Sdk` entry build writes to `AcaciaMetadataAssemblyList`; the player build, the editor's script build and its managed importer loader read every list through it |
| `nativeaot` | `NativeAotBuilder`, `NativeAotError` |
| `macos`, `src/runtime_config.rs` | `CORECLR_HARDENED_RUNTIME_ENTITLEMENTS`, `coreclr_hardened_runtime_entitlements_xml`; `retain_coreclr_runtime_config` |
| `dotnet-sdk.toml` | The SDK version and one archive URL and SHA-512 per host |

## Key types

- `DotnetSdk`: a provisioned SDK (canonical root, executable, version, host, private CLI home).
  `command_in` builds a command that sees only that SDK: its root first on `PATH` and in
  `DOTNET_ROOT`, with multilevel lookup, telemetry, node reuse, shared compilation, the ASP.NET
  development certificate and root overrides off. The CLI home is both its `DOTNET_CLI_HOME` and its
  `HOME`, so what .NET and NuGet keep per user stays in the cache.
- `DotnetSdkControl`: one deadline and cancellation flag for every wait and step.
- `NativeAotBuilder`: built from a project, the engine output root and the package defines, which
  fix the engine's root; output directory, configuration, runtime identifier, `PATH` directories and
  MSBuild properties follow.
- `EngineBuildSettings`: the defines, editor, browser and NativeAOT flags that change what
  `Acacia.Engine` compiles; `output_root` and `msbuild_arguments` derive from it.

## Flow

`ensure_pinned_dotnet_sdk` detects the host and checks the embedded
`dotnet-sdk.toml`: the active schema, an SDK version equal to `global.json`
(which must disable roll-forward and prerelease SDKs), exactly the six supported
hosts, each with its official download URL and a lowercase SHA-512. An install
answers its own SDK (`Bundle::dotnet_toolchain_dir`). Any other tool, holding
the install lock, reuses `sdk` in its cache directory when marker, executable,
SDK anchor and single hostfxr check out; otherwise it downloads, extracts into a
temporary directory, checks, writes the marker there and renames it into place.
The cache directory, under toolchains/dotnet in `AcaciaPaths::cache_dir`, is named
by 8 bytes of a SHA-256 of the manifest bytes and the host and also holds the CLI home and, in its
`nuget`, the packages: their paths have to fit in Windows' 260 characters. Every
answer runs `dotnet --version` and requires the exact pin; `find_pinned_dotnet_sdk`
stops before that.

`NativeAotBuilder::build` provisions the SDK, builds the source generator
(found beside or above the project) and runs `dotnet publish` with
`PublishAot` and the NativeAOT engine flags. It finds the library by
assembly name and extension: a static archive for iOS, dll, dylib,
otherwise so. `linux-bionic` adds `DisableUnsupportedError` and
`PublishAotUsingRuntimePack`; other targets on a macOS host get openssl and
brotli directories on `LIBRARY_PATH` for the ILC link.

## Invariants and decisions

1. One SDK, exactly: `global.json` pins the version with roll-forward off, `dotnet-sdk.toml` names
   the same version and the probe must report it. Commands run the private executable only.
2. Downloads come only from builds.dotnet.microsoft.com over HTTPS, cap at 1 GiB, refuse content
   encodings and fail on a SHA-512 mismatch. Extraction takes only confined relative paths, capped
   at 4 GiB.
3. An install appears whole: the marker is written inside the temporary directory before the rename,
   and an incomplete root is removed before a retry. The cache identity hashes the manifest bytes
   with the host, so a changed `dotnet-sdk.toml` or another host selects another directory.
4. `DotnetSdk::write_hostfxr_marker` writes the private hostfxr path beside a runtime config as
   `DOTNET_HOSTFXR_MARKER_FILE`; `crates/acacia-script-cs/src/hosting/hostfxr.rs` reads it to load
   that hostfxr. The write is atomic and skipped when the content matches.
5. An install uses no SDK but its own and never writes to it: a damaged one is an error that asks to
   install the engine again. So `DotnetSdk::ensure_wasm_tools` puts the `wasm-tools` workload,
   without a manifest update, into a copy (`sdk-wasm`, beside the CLI home), once per SDK, with a
   marker written under the same lock. It copies first, since the workload's records name its
   directory.
6. `NativeAotBuilder::build` always runs the publish. Whether one can be skipped depends on the
   target, the defines, the MSBuild properties and the SDK, so that choice belongs to a caller that
   knows all of them.
7. `.config/vendor/tools.cmake` reads `dotnet-sdk.toml` line by line for the same host archive, so
   the file keeps one key and quoted value per line.
8. `output_root` places every root inside the engine output root `acacia_paths::engine_output_root`
   names (a checkout's `target`, a snapshot's cache directory): one rule, one read of the stamp, and
   a source with no output root is the caller's error, never another root. `dotnet` inside it
   belongs to `WHOLE_ENGINE`, the plain editor build that tests read without building; every other
   value writes under `dotnet/filtered/<key>`, a SHA-256 of the defines as a set and the flags.
   Every `dotnet` call into a root, the NativeAOT publish and its source generator build included,
   holds that root's `.lock`. `Directory.Build.props` refuses an engine build without a root.
   Packing `Acacia.Sdk` stays checkout-only: `ensure_acacia_sdk_source` answers the bundle's feed in
   an install. The feed keeps its package when a pack holds the same entries, since the package's
   bytes name the private SDK home. The `acacia-build` binary builds against
   `acacia_paths::engine_source_root`.
9. Engine package ids resolve only from the local feed: the generated `NuGet.Config` clears
   inherited sources and mappings and maps `Acacia.*` to the `Acacia` source alone, `*` to
   nuget.org; NuGet's longest pattern wins. `DotnetSdk::with_project_acacia_sdk_source` writes the
   bytes of the private home's file to the project's root too, where NuGet finds them for a restore
   the engine does not start, and only when they would change. The second line marks the file as
   generated. A project `NuGet.Config` without the mark, in any spelling, is the user's: it is never
   written, and is answered as `AuthoredNugetConfig` once per process, whose text says what the file
   lacks.

## Dependencies

- First party: `acacia-scripting-core` (`DOTNET_HOSTFXR_MARKER_FILE`),
  `acacia-process-supervisor` (captured runs, cancellation, file locks),
  `acacia-file-lock`, `acacia-fs`, `acacia-paths`, `acacia-download`
  (streaming download, SHA-512 verification, archive extraction).
- External: `ureq`, `sha2`, `toml`, `serde`, `serde_json`, `clap`, `dunce`, `thiserror`.
- Dependents: `acacia-build`, `acacia-dev-bundle`, `acacia-dev-fixtures`,
  `acacia-editor` and `acacia-editor-host`; the tests of `acacia-script-cs`,
  `acacia-runtime`, `acacia-cli`, `acacia-import` and `acacia-test-runner`.

## Testing

- `src/tests/dotnet_sdk/` runs against local fixtures (manifest hosts, cache reuse, a shipped SDK,
  identities, hostfxr, version checks, workload, cancellation); `src/tests/acacia_sdk/` tests SDK
  feed lookup, packing and the generated NuGet config, private and in a project;
  `src/tests/dotnet_output/`, `nativeaot/`, `macos/`, `metadata_assembly_list/`,
  `tests/integration/acacia_build_bin.rs`.
- `engine_publishes_through_nativeaot` (ignored): `quality.nativeaot-link` runs it by name.
- Steps: `breadth.acacia-scripting-build`, `quality.nativeaot-link`.

## Entry points

- `ensure_pinned_dotnet_sdk`: `acacia-build`, `acacia-editor-host`,
  `acacia-dev-bundle`; `find_pinned_dotnet_sdk`: `acacia-cli` (`doctor`).
- `NativeAotBuilder`: the player build in `acacia-build`; `EngineBuildSettings`
  and the lock: `acacia-build`, `acacia-dev-bundle`, `acacia-editor`.
- The `acacia-build` binary: native-aot with project, output, configuration and rid.
