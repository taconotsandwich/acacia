# acacia-dev-bundle

The `just bundle` tool: builds and stages an Acacia application bundle for
the host from an engine profile or package, packages it as a DMG or
tarball, installs the normal application and manages named development
slots.

Package: none. Zone: dev.

## Responsibilities

- Resolves a profile or package selector into an editor build plan, runs
  the .NET and cargo builds it needs, builds the editor and launcher
  applications through `acacia-build`, and stages the result under the
  workspace target directory.
- Signs macOS development binaries with a fixed identity, and signs,
  wraps and optionally notarizes a packaged `.app`.
- Installs, reinstalls and uninstalls the normal application, and
  installs, activates, lists and removes named development slots with
  their command links.

## Layout

| Module | Responsibility |
|---|---|
| `bundle` | `cmd_bundle`: dispatches `build`, `install`, `reinstall`, `uninstall`, `dev` and help |
| `dev_bundle` | `cmd_build_bundle`, `build_bundle`, `BuildBundleOutput`, `BundleError`: the build and stage pass, staging lock and top-level error enum |
| `src/dev_bundle/options.rs`, `src/dev_bundle/plan.rs` | `BuildBundleOptions`; `prepare_bundle_plan` resolves the selector (`BuildSelectorSource`) and writes the schema-tagged editor package build manifest |
| `src/dev_bundle/cargo.rs`, `src/dev_bundle/dotnet.rs`, `src/dev_bundle/project.rs` | Cargo builds of the CLI, play child and import worker; .NET builds and `Acacia.Sdk` local NuGet packing; editor and launcher builds |
| `src/dev_bundle/stage.rs`, `src/dev_bundle/platform.rs` | Headed macOS, headed Linux and CLI-only staging; host and target platform detection (`HostPlatformError`) |
| `src/dev_bundle/native_libs.rs`, `src/dev_bundle/native_libs/` | `finish_native_libs`, `NativeLibsError`: uses `acacia-native-libs` (`pinned_library_dirs`, `needed_libraries`, `stage_libraries`) to copy shared libraries into a bundle copy with its licenses and sources; `macho.rs` plans macOS install-name and run-path edits, `check.rs` refuses a finished bundle that still loads or searches outside itself |
| `src/dev_bundle/sign.rs`, `src/dev_bundle/package.rs` | Development signing and `seal_dev_app`; `package_macos_app` (signed DMG, `notarytool`) and `package_tarball` |
| `app_install` | The normal installation: `Layout`, its `Receipt` and a `Transaction` that replaces the payload, desktop entry and command link together |
| `dev_install` | Named slots: `BundleId`, `BundleLayout`, schema-checked receipts and active-slot state, ownership markers, command links, activation and inventory |
| `install_copy`, `install_error`, `nuget_source`, `target_platform` | Copy following file links; `InstallError` for normal and slot installation failures; user `NuGet.Config` registration of the bundle's `Acacia` SDK source; `BundleTargetPlatform` over `TargetPlatform` |

## Key types

- `BuildBundleOutput`: the staged bundle path, an optional package path,
  the canonical selector and resolved packages, the target platform, and
  the staging lock held while the caller uses the bundle.
- `BundleBuildPlan`: the manifest path, managed defines, the cargo
  features of each binary and the `BundleArtifact`s to build.
- `MacosPackageOptions`: the codesign identity (ad hoc `-` when none is
  given) and an optional notarization profile.
- `BundleLayout` and `SlotLocations`: the prefix, its `bin` directory,
  the slots under share/acacia/dev-bundles, `active.json` and each
  slot's `payload` and `receipt.json`.

## Flow

1. `build_bundle` takes the staging lock, resolves the plan (`core` unless
   named), captures the engine identity, builds .NET and the cargo
   binaries, then checks the source identity is unchanged. The CLI and
   play child use `scoped_cargo_features` from `acacia-engine-packages`;
   the CLI also enables `import`, and `editor` for a plan with `acacia-editor`.
2. A plan with the editor or launcher artifact builds both applications
   and stages a headed bundle (target/dev-app.noindex/acacia.app on
   macOS, target/dev-bundle/acacia-<platform> on Linux); otherwise a
   CLI-only tree is staged under target/dev-bundle. Every staged bundle
   holds the engine source snapshot at `Bundle::engine_source_dir`.
3. With `--package`, the stage is deep-copied to real files, given its
   native libraries, signed and wrapped in a DMG, or archived as
   `.tar.gz`.
4. `install` builds a release bundle of the named `full` profile, copies
   it into a transaction directory, bundles the native libraries into the
   copy, signs it on macOS and commits payload, desktop entry, receipt and
   `acacia` link together. `dev install` builds a bundle into a named slot
   and re-points the command links only when that slot is active.

## Invariants and decisions

1. One bundle build at a time per checkout: the staging lock is a regular
   file in the target directory, never a symlink.
2. The engine identity is captured before the builds and must be
   unchanged after them, so a bundle never mixes two sources.
3. A headed bundle needs the `acacia-ui` and `scripting-rs` features and
   fails before any cargo build without them.
4. macOS development binaries are signed with fixed per-tool identifiers
   so privacy grants and debugger attach survive rebuilds; staged `.app`
   entries are symlinks, so packaging and installs copy real files first.
5. An install checks its signing identity before the build by signing a
   throwaway file, so a bad identity fails in seconds; packaging flags
   are validated before any cargo build.
6. The normal installation never touches a development slot, and every
   slot operation holds the slot lock and acts only on payloads that
   carry its owner marker; failures roll back links and payloads.
7. Bundle ids match `[a-z0-9][a-z0-9_-]` up to 64 bytes.
8. A package selection's managed engine and editor build, clean and stage
   from the root `EngineBuildSettings::output_root` names for its defines
   and flavour, which every `dotnet` call receives as
   `AcaciaDotnetOutputRoot` while holding the root's lock; only the whole
   engine's plain editor build, which tests read without building, uses
   target/dotnet. The source generator and weaver build under that root.
9. Native libraries are bundled into real-file copies only: a staged
   bundle links its tools into `target/` and finds the pinned libraries
   through the development environment (absolute install names on macOS,
   `LD_LIBRARY_PATH` on Linux), and `finish_native_libs` refuses a linked
   tool, so it never edits build output. A library comes from a native
   prefix, a lib folder whose sibling `share/licenses` holds the license
   files, source archives and `SOURCES.txt`; a library without them, or
   from two prefixes, is not bundled, and those files go to
   `resources/licenses/native`. On macOS every dylib id and reference
   becomes `@rpath/<file name>`, every run-path entry outside the bundle
   is deleted, each tool gets `Bundle::native_rpath` and each dylib
   `@loader_path`, and every edited file is signed ad hoc until the
   bundle's own signing. The dev slot signing plan signs the dylibs first. `check.rs` then
   fails the copy when any tool or bundled library names a dependency
   that is neither bundled nor an operating system library, has an
   absolute or bundle-leaving run path or a dylib id other than
   `@rpath/<file>`, when the play child loads a bundled library, or when
   the license folder lacks `SOURCES.txt` or a source archive it names.

10. Every bundle carries the engine source it was built from at
    `Bundle::engine_source_dir`, the samples inside it, because every
    game build compiles engine source: the files Git tracks, with their
    working-tree content, and `vendor/`, with `engine-build.json` at its
    root holding the identity `build_bundle` captured, copied by
    `acacia_project::native_plugins::engine_snapshot::retain`. Staging
    fails when a tracked file or `vendor/` is missing, the source changes
    during the copy, or its identity is not the captured one. Normal installs, slots and packages carry it
    as part of the payload.

## Dependencies

- `acacia-build` (application builds, platforms, `EnvOverrides`),
  `acacia-engine-packages` (plans, artifacts, features),
  `acacia-engine-identity` (capture), `acacia-project`,
  `acacia-scripting-build`, `acacia-paths` (install layouts),
  `acacia-file-lock`, `acacia-fs`, `acacia-native-libs`, `acacia-dev-support`;
  `goblin` reads the Mach-O load commands and `check.rs` ELF/Mach-O headers.
- Dependents: none; the `bundle` recipe in `justfile` runs it.

## Features

- The prebuilt child uses the same runtime switches as a default project in Play.
- `acacia-ui` and `scripting-rs`: forward to `acacia-build` so the
  editor and launcher projects compile; `just bundle` turns both on.

## Testing

- `src/tests/`: options, plan, cargo and .NET arguments, platforms,
  staging (the engine source snapshot holds exactly the tracked files,
  `vendor/` and its stamp, and `cargo metadata --locked` resolves it),
  signing and packaging, the normal install transaction, and
  slot install, activation, links, metadata, inventory and uninstall,
  with security cases in `src/tests/dev_install/named_security_tests/`.
- `tests/integration/`: help and slot command routing, and normal
  uninstall, without build tools.
- Steps: `breadth.acacia-dev-bundle`; `release.real-macos-signing-dmg`
  and `release.real-unix-tarball` run
  `ad_hoc_packaging_deep_signs_real_files_and_builds_a_verifiable_dmg`
  and `tarball_has_versioned_dir_real_exec_files_and_no_symlinks` by
  exact name.

## Entry points

- The `acacia-dev-bundle` binary behind `just bundle`: `build`,
  `install`, `reinstall`, `uninstall`, and `dev` with `install`, `use`,
  `list` and `uninstall`.
- Library: `cmd_bundle`, `cmd_build_bundle`, `build_bundle`,
  `host_target_platform`, `macos_editor_helper_app_path`,
  `macos_editor_helper_executable_path`.
