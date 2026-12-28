# acacia-dev-bundle

The `just bundle` tool: builds and stages an Acacia application bundle for
the host from an engine profile or package, packages it as a DMG or tarball,
installs the normal application and manages named development slots.

Package: none. Zone: dev.

## Responsibilities

- Resolves a profile or package selector into an editor build plan, runs the
  .NET and cargo builds it needs, builds the editor and launcher through
  `acacia-build` and stages the result under the engine output root of its
  source: a checkout's `target`, or the cache directory of an exported source.
- Completes real-file bundle copies with native libraries, nasm and a .NET SDK, signs macOS
  binaries with a fixed identity, and signs, wraps and notarizes packages.
- Installs, reinstalls and uninstalls the normal application; installs,
  activates, lists and removes named development slots and their links.

## Layout

| Module | Responsibility |
|---|---|
| `bundle` | `cmd_bundle`: dispatches `build`, `install`, `reinstall`, `uninstall`, `dev` and help |
| `dev_bundle` | `cmd_build_bundle`, `build_bundle`, `BuildBundleOutput`, `BundleError`: the build and stage pass, staging lock and top-level error enum |
| `src/dev_bundle/options.rs`, `plan.rs`, `cargo.rs`, `dotnet.rs`, `project.rs` | `BuildBundleOptions`; `prepare_bundle_plan` resolves the selector (`BuildSelectorSource`) and writes the schema-tagged editor package build manifest; cargo builds of the CLI, play child, deduplicated import worker and, for a bundle with the managed engine, the test runtime (`acacia-runtime-cdylib` with the selection's runtime features and `test-fixtures`), which `copy_dotnet_bundle` puts at `Bundle::test_runtime_library` beside `Acacia.Testing`; .NET builds and `Acacia.Sdk` local NuGet packing; `preflight_headed_applications` and tool app builds |
| `src/dev_bundle/stage.rs`, `platform.rs` | Headed macOS (`Info.plist` with `CFBundleDocumentTypes` and `UTExportedTypeDeclarations` for `*.acaprj` / `dev.acacia.project`), headed Linux and CLI-only staging; host and target platform detection (`HostPlatformError`) |
| `src/dev_bundle/finish.rs`, `src/dev_bundle/native_libs.rs`, `src/dev_bundle/native_libs/` | `finish_bundle_copy`: `finish_native_libs`, then on x86-64 Linux the `nasm` on the path with its license at `Bundle::nasm_dir`, then the pinned .NET SDK with its license and notices at `Bundle::dotnet_toolchain_dir` of a bundle with the managed engine; `finish_native_libs`, `NativeLibsError`: uses `acacia-native-libs` (`pinned_library_dirs`, `needed_libraries`, `stage_libraries`) to copy shared libraries into a bundle copy with its licenses and sources; `macho.rs` plans the macOS edits: every dylib id and reference becomes `@rpath/<file name>`, every run-path entry outside the bundle is deleted, each tool gets `Bundle::native_rpath`, the test runtime `Bundle::test_runtime_rpath` and each dylib `@loader_path`, and every edited file is signed ad hoc until the bundle's own signing (the dev slot signing plan signs the dylibs first); `check.rs` fails a finished bundle copy that still loads or searches outside itself: a tool, the test runtime or a bundled library naming a dependency that is neither bundled nor an operating system library, the test runtime naming `@executable_path`, an absolute or bundle-leaving run path, a dylib id other than `@rpath/<file>`, the play child loading a bundled library, or a library file whose license folder lacks `SOURCES.txt` or a source archive it names; the managed assemblies a prefix keeps in `lib/dotnet` are no library |
| `src/dev_bundle/sign.rs`, `package.rs` | Development signing and `seal_dev_app`; `package_macos_app` (signed DMG, `notarytool`; `MacosPackageOptions` hold the codesign identity, ad hoc `-` when none is given, and an optional notarization profile) and `package_tarball` |
| `app_install`, `dev_install` | The normal installation (`Layout`, its `Receipt` and a `Transaction` that replaces the payload, desktop entry with `%f` and `MimeType=application/x-acacia-project;`, XDG MIME XML `share/mime/packages/acacia.xml` for `*.acaprj`, and command link together, refreshing Linux MIME/desktop databases and making/removing `Bundle::cache_dir`); named slots (`BundleId`, `BundleLayout`, schema-checked receipts and active-slot state, ownership markers, command links, activation and inventory) |
| `install_copy`, `install_error`, `nuget_source`, `target_platform` | Copy following file links; `InstallError` for normal and slot installation failures; user `NuGet.Config` registration of the bundle's `Acacia` SDK source, and its removal with whatever only it put into `~/.nuget`; `BundleTargetPlatform` over `TargetPlatform` |

## Key types

- `BuildBundleOutput`: the staged bundle path, an optional package path, the
  canonical selector and packages, the target platform and the staging lock held
  while the caller uses the bundle.
- `BundleBuildPlan`: the manifest path, managed defines, each binary's cargo
  features and the `BundleArtifact`s to build.
- `BundleLayout` and `SlotLocations`: the prefix, its `bin`, the slots in
  share/acacia/dev-bundles, `active.json`, slot `payload` and `receipt.json`.

## Flow

1. `build_bundle` takes the staging lock, resolves the plan (`core` unless
   named), captures the engine identity, builds .NET and the cargo binaries,
   then checks the identity is unchanged. The CLI and play child use `scoped_cargo_features` from
   `acacia-engine-packages`; the child, which plays a client, also enables `presentation`, and the
   CLI `import`, and `editor` when the selection has `acacia-editor`.
2. A plan with the editor or launcher artifact builds both applications and
   stages a headed bundle (dev-app.noindex/acacia.app on macOS,
   dev-bundle/acacia-<platform> on Linux, in the output root); otherwise a
   CLI-only tree is staged under dev-bundle, with the engine source snapshot.
3. With `--package`, the stage is deep-copied to real files, completed by
   `finish_bundle_copy`, signed and wrapped in a DMG, or archived as `.tar.gz`.
4. `install` copies a release bundle of the named `full` profile into a transaction
   directory, completes and (on macOS) signs the copy, and commits payload, desktop
   entry, receipt and `acacia` link together. `dev install` builds into a named slot,
   re-pointing the command links only when it is active.

## Invariants and decisions

1. One bundle build at a time per source: the staging lock is a regular file in
   the output root, never a symlink. The engine identity is captured before the
   builds and must be unchanged after them, so a bundle never mixes two sources.
2. Headed bundles preflight `HEADED_APPS` via `BuildContext::new` before
   any build (`MissingHeadedAppFeatures`). Install checks its signing
   identity and packaging flags up front, failing in seconds.
3. macOS development binaries are signed with fixed per-tool identifiers so
   privacy grants and debugger attach survive rebuilds; staged `.app` entries
   are symlinks, so packaging and installs copy real files.
4. The normal installation never touches a development slot; every slot
   operation holds the slot lock, acts only on payloads that carry its owner
   marker and rolls back links and payloads on failure. Bundle ids match
   `[a-z0-9][a-z0-9_-]` up to 64 bytes.
5. A selection's managed engine and editor build, clean and stage from
   the root `EngineBuildSettings::output_root` names for its defines and
   flavour in `acacia_paths::engine_output_root`, passed to every `dotnet`
   call as `AcaciaDotnetOutputRoot` under the root's lock (none: an error
   before `dotnet` runs). The whole engine's plain editor build owns its
   `dotnet`, where the source generator, weaver and `Acacia.Sdk` build.
6. Native libraries are bundled into real-file copies only: a staged bundle
   links its tools (bar the headed Linux CLI) into the cargo output and finds
   the pinned libraries through the development environment (absolute install
   names on macOS, `LD_LIBRARY_PATH` on Linux), and `finish_native_libs` refuses
   a linked tool, so it never edits build output. A library comes from a native
   prefix, a lib folder whose sibling `share/licenses` holds its license files,
   source archives and `SOURCES.txt`, which go to `resources/licenses/native`;
   one without them, or from two prefixes, is not bundled.
7. Every bundle carries the engine source it was built from, with the samples,
   at `Bundle::engine_source_dir`, because every game build compiles engine
   source: the files Git tracks, as they are in the working tree, with
   `engine-build.json` holding the identity `build_bundle` captured, copied by
   `acacia_project::native_plugins::engine_snapshot::retain`. Staging fails
   when a tracked file is missing or the source is not the captured one.
8. A bundle build writes under its source's `acacia_paths::engine_output_root`:
   staging lock, editor package build manifest, stages, applications, packages
   and, unless `CARGO_TARGET_DIR` names another, the output of every cargo call.
   An exported source has `engine-build.json` and no `.git`: a CLI-only bundle
   builds from it and leaves it as exported, and the snapshot of a tree without
   `.git` holds every file in it.
9. What the engine brings in stays with it. A finished copy carries nasm and the .NET
   SDK; a staged bundle uses the host's. A Linux installation has `engine-cache`
   beside its payload, kept by reinstall; a sealed macOS app uses `Library/Caches`.
   Uninstall leaves only that, projects, preferences, editor state and slots.

## Dependencies

- `acacia-build` (application builds, platforms, `EnvOverrides`),
  `acacia-engine-packages` (plans, artifacts, features), `acacia-engine-identity`
  (capture), `acacia-asset`, `acacia-project`, `acacia-scripting-build`,
  `acacia-paths` (install layouts), `acacia-file-lock`, `acacia-fs`,
  `acacia-native-libs`, `acacia-dev-support`; `goblin` reads Mach-O load commands and
  ELF/Mach-O headers.
- Dependents: none; the `justfile` `bundle` recipe runs it.

## Features

- `headed`: catalog-synced by `just packages sync --write`, forwarding every
  `acacia-build` feature in `acacia-editor`'s closure; `just bundle` turns it on.

## Testing

- `src/tests/`: options, plan, cargo and .NET arguments, platforms, staging (the
  engine source snapshot holds exactly the tracked files and its stamp, and
  `cargo metadata --locked` resolves it), signing, packaging, the normal install transaction, and slot install, activation, links, metadata,
  inventory, uninstall and security (`dev_install/named_security_tests/`).
- `tests/integration/`: help and slot command routing, and normal uninstall,
  without build tools. Steps: `breadth.acacia-dev-bundle`;
  `release.real-macos-signing-dmg` and `release.real-unix-tarball` run
  `ad_hoc_packaging_deep_signs_real_files_and_builds_a_verifiable_dmg` and
  `tarball_has_versioned_dir_real_exec_files_and_no_symlinks` by exact name.
- `tests/integration/installed_engine.rs` (Unix, ignored; run by
  `release.installed-engine-isolation` by exact name): exports the checkout
  without `.git`, dev-installs a CLI-only bundle of its C#, Rust, 3D animation,
  audio and input packages into a read-only prefix, deletes the export, and has the
  installed CLI, in a cleared environment without `pkg-config` or CMake, build a C# and
  a native-plugin sample for client and server. The payload must stay as it was,
  the user's cache get no SDK, and nothing appear outside ACACIA_HOME,
  CARGO_HOME, rustup home, temporary directory and projects.

## Entry points

- The `acacia-dev-bundle` binary behind `just bundle`: `build`, `install`,
  `reinstall`, `uninstall` and `dev` (`install`, `use`, `list`, `uninstall`).
- Library: `cmd_bundle`, `cmd_build_bundle`, `build_bundle`,
  `host_target_platform`, `macos_editor_helper_app_path`,
  `macos_editor_helper_executable_path`.
