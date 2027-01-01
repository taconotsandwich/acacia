# acacia-paths

Where Acacia keeps things on disk: the per-user directories, the
machine-local folders inside a project, the layout of an install, the
per-user runtime directory, and the crash-safe and private file writes
the rest of the engine builds on.

Package: none. Zone: runtime.

## Responsibilities

- Names every per-user and per-project location in one place, so the
  launcher, the editor, the CLI, the build and the player agree on it.
- Owns how one engine executable finds the others in an install, the
  managed runtime and the resources.
- Owns which engine source a tool builds games against and where builds
  of that source write.
- Owns atomic file replacement, user-private files and the GPU pipeline
  cache on disk.
- Reads no project manifest and knows no package.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `AcaciaPaths` (settings, state, data, cache and logs directories), `home_dir` and `data_dir`, the project folders under `PROJECT_MACHINE_LOCAL_DIR` (`project_cache_dir`, `project_packages_dir`, `project_bindings_dir`, `project_shaders_dir`), `project_builds_dir`, `editor_scripts_native_dir`, `editor_server_scripts_native_dir`, `editor_script_metadata_assembly_list`, `editor_server_script_metadata_assembly_list`, `project_path_key`, `find_workspace_root` |
| `user_dirs` | `home_dir`, `data_dir` and `PlatformDirs`: XDG base directories with `HOME` and `getpwuid_r` fallback on Unix, `Library` directories on Apple targets, Known Folders on Windows, `None` on wasm32 |
| `engine_root` | `engine_source_root`, `engine_output_root` and `ManagedToolSource`, exported from the crate root |
| `install`, `bundle` | `InstallLayout`, `Bundle` and `Tool`: each engine executable, the managed runtime (`dotnet_dir`, `dotnet_sdk_source_dir`), the .NET SDK (`dotnet_toolchain_dir`) and nasm (`nasm_dir`) an install builds games with, the caches beside a prefix tree (`cache_dir`), the engine library built for tests beside it with its run-path entry to the native libraries (`test_runtime_library`, `test_runtime_library_name`, `test_runtime_rpath`), the shared native libraries (`native_libs_dir`), the engine source snapshot (`engine_source_dir`, which holds the samples), with the run-path entry each tool needs to find them (`native_rpath`), and the resources of a macOS app bundle, a prefix tree or loose Cargo output; `outer_macos_contents_dir_from_helper_executable` |
| `runtime` | The per-user runtime directory (`runtime_dir`, `ensure_runtime_dir`) and the editor control socket names: by project (`editor_control_socket`, `editor_control_sockets`) and by process (`process_control_socket_name`) |
| `durable_fs` | `atomic_write`, `write_exclusive_synced`, `rename`, `replace`, `sync_directory` |
| `private_file` | `create_private_file`: a file only the current user can open |
| `pipeline_cache` | `DiskPipelineCache`, the GPU pipeline cache file; `share_directory`, which gives a started program this process's pipeline cache directory; left out on wasm32 |
| `nuget_config` | `GENERATED_NUGET_CONFIG_FILE_NAME`, `GENERATED_NUGET_CONFIG_MARKER` and `is_generated_nuget_config`: what tells the NuGet configuration the engine generates in a project from the user's own |
| `project_relative` | `normalize_project_relative_path`, `existing_project_relative_file`, `writable_project_relative_file` and `ProjectRelativePathError`: the check every path a project's own files name passes |

## Key types

- `AcaciaPaths`: the user's directories, from the platform (`discover`)
  or under one root (`from_root`, or `ACACIA_HOME`). Its methods name the
  launcher, editor, per-project and package-cache files inside them.
- `InstallLayout`: `Bundle` (macOS app or prefix tree) or `Flat` (Cargo
  output); `tool` gives the path of any `Tool`.
- `DiskPipelineCache`: one pipeline cache file per executable build (its
  length and modification time), backend and device, loaded and saved by
  `acacia-rhi-ash` and `acacia-rhi-wgpu`.

## Invariants and decisions

1. `project_path_key` is a UUID v5 over a fixed project-path URL prefix
   and the canonical path's bytes (UTF-16 LE on Windows). Per-project
   state and settings directories and the control socket names are keyed
   by it, so it must not change. A socket name keeps 16 hex digits of it
   so the whole path fits the 104 bytes macOS allows.
2. The machine-local stores of a project (build cache, package
   checkouts, generated bindings, compiled shader cache) live under
   `PROJECT_MACHINE_LOCAL_DIR`, so a project needs one ignore rule. The
   build cache (`project_cache_dir`) holds only what a build writes
   again. The bindings root (`project_bindings_dir`) and shader cache
   root (`project_shaders_dir`) sit beside it, not inside, because a
   `dotnet clean` wipes the build cache, and outside the asset root and
   import store, where the watcher or store validator would reject them.
   `editor_script_metadata_assembly_list` names the list shared by editor
   script builds, App-host test builds and managed importers, and
   `editor_server_script_metadata_assembly_list` the list of the editor's
   script builds for a server, which no importer reads.
   `editor_scripts_native_dir` names both builds' weaver output directory
   and `editor_server_scripts_native_dir` the one beside it that holds the
   scripts of a project's dedicated server. Build products sit beside
   `PROJECT_MACHINE_LOCAL_DIR`, under `project_builds_dir`, so every tool
   that ignores or walks them names one root.
3. On Unix `ensure_runtime_dir` creates the directory mode 0700 and
   refuses one that is not a directory, belongs to another user or is
   open to others, so a directory planted by another local user cannot
   capture a control socket. On Linux it is an `acacia` directory under
   `XDG_RUNTIME_DIR` when that is absolute; elsewhere on Unix it is a
   per-uid directory under the temp directory.
4. A directory is an install only when its resources hold
   `INSTALL_IDENTITY_FILE` (`engine-build.json`), so a Cargo or system
   bin directory never counts. `InstallLayout::of_executable` judges the
   launch path before the canonical one, so a linked CLI stays with the
   install it was started from. `acacia-dev-bundle` stages bundles from
   the same `Bundle` and `Tool` table every tool looks them up in.
5. `atomic_write` writes a unique sibling, syncs it, renames it over the target
   (on Windows with a write-through `MoveFileExW`) and syncs the directory.
6. `create_private_file` creates mode 0600 on Unix; on Windows the file stays
   unshared until a protected DACL with only the current user's entry is in place.
7. `DiskPipelineCache` never waits for another process: `load` reads the
   last whole record, or `None` if its magic, key, length or SHA-256 does
   not match; `save` is `WouldBlock` while the `.lock` is held, replaces
   the file by an atomic rename without `sync_all`, prunes to 64 files
   and 128 MiB, oldest first, and refuses empty payloads and payloads
   over `MAX_PIPELINE_CACHE_BYTES`.
8. `engine_source_root` is the engine source a tool builds games
   against: an install's `Bundle::engine_source_dir`, or else the checkout
   the crate was compiled from (`CARGO_MANIFEST_DIR`). This is the one
   place a tool reads the compile-time root. `engine_output_root` names
   where builds of a source write: `<root>/target` for a Git checkout, and
   for any other source `engine/<key>` under `cache_dir`, where the key is
   the first 16 hex digits of a SHA-256 of the canonical root, a NUL and
   the bytes of its `engine-build.json`, so a read-only snapshot is never
   written and two snapshots of one commit with different content never
   share outputs. A source with neither `.git` nor a readable stamp is an
   error, never a fallback.
9. `ManagedToolSource` is the one rule for where a tool takes the managed
   engine assembly, source generator and weaver: `ACACIA_ENGINE_DIR` when
   set and not empty, else an install's `Bundle::dotnet_dir` only, else
   the checkout's whole-engine .NET build, which the caller builds first. A
   prebuilt directory is read as it is, never mixed with a checkout's build.
10. A path a project names is untrusted, since a project can come from anywhere.
    `project_relative` takes one only when it is relative and has no `..`,
    drive, share or control character, reading `\` as `/`; then the file, or for
    one not yet written its nearest existing folder, must canonicalize inside
    the canonical project folder, so no link inside the project leads a write
    out of it.
11. An installed engine keeps its caches with it: `discover` answers
    `Bundle::cache_dir` when the running tool's install has that folder, which only
    the normal Linux installation makes, else the platform's cache; `ACACIA_HOME`
    comes before both. A game such a tool starts lies outside the install, so its
    command is told the directory (`share_directory`), unless it names its own.

## Dependencies

- No workspace crate except `acacia-file-lock` (not on wasm32). External: `uuid`,
  `thiserror`, `sha2`, `tempfile`; `libc` on Unix, `windows-sys` on Windows.
- Dependents: runtime crates (`acacia-app`, `acacia-asset`, `acacia-node`,
  `acacia-storage`, `acacia-scripting-ffi`, `acacia-terrain`, `acacia-rhi-ash`,
  `acacia-rhi-wgpu`) and the tools (`acacia-project`, `acacia-build`,
  `acacia-cli`, `acacia-pkg`, `acacia-import`, `acacia-run`,
  `acacia-rendering-shader-aot`, `acacia-scripting-build`, `acacia-launcher`,
  `acacia-play-child`, the editor crates, `acacia-dev-bundle`, `acacia-engine-identity` with `capture`).

## Testing

- `src/tests/` mirrors the modules, with `src/tests/private_file/windows.rs`
  reading the DACL back on Windows; `project_relative.rs` refuses absolute,
  `..`, drive and share paths, and on Unix links that lead out of the project.
- `src/tests/lib/mod.rs` and `src/tests/user_dirs.rs` cover platform directory
  rules and rerun the test binary as a child process for `ACACIA_HOME`, XDG and
  `HOME` discovery and `find_workspace_root`, which read the process environment
  and working directory.
- `src/tests/engine_root/mod.rs` holds the engine source and output roots, with
  a child process for the cache `ACACIA_HOME` names, and the managed tool
  sources; `src/tests/lib/user_files.rs` the files under an explicit root.
- Step: `breadth.acacia-paths`.

## Entry points

- Environment: `ACACIA_HOME` (an absolute root for every user directory), `ACACIA_PIPELINE_CACHE_DIR`
  (the pipeline cache directory) and `ACACIA_ENGINE_DIR` (prebuilt managed engine assemblies and tools).
