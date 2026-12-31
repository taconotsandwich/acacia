# acacia-editor-runtime

The live-engine play backend: a `PlayModeBackend` that owns a windowless
`App`, enters a project's world into it, ticks frames, reads the world
back and renders it offscreen, with extension points the package editor
crates fill so the runtime names no package.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Implements `PlayModeBackend` as `RuntimePlayBackend`: enter, step, exit,
  snapshots and world diffs, live node edits, script commands and input,
  script reloads, inspection and navmesh bakes.
- Builds the play app from the project's engine packages, authored
  settings, imported assets and scripts: C# scripts through
  `acacia-script-cs`, and Rust scripts linked into the image or loaded
  from plugin dylibs with `native-play`.
- Plays a game's client, with a picture or headless, or its dedicated server.
- Renders a world to an image outside Play (`render_frame`) in an app of
  its own built on the player's plugin assembly.
- Drives frames from a `ControlledClock` instead of wall time when a test
  or comparison asks for one.
- Hosts project tests with `project-tests` (discovery and `TestHost::App`
  sessions) and `editor-project-tests` (`EditorSession` authoring tests
  and offscreen World View capture).

## Layout

| Module | Responsibility |
|---|---|
| crate root | `RuntimePlayBackend`, its builders and test accessors |
| `backend`, `enter`, `play_start`, `project_config` | The trait implementation, Play entry, package and settings application (`acacia_app::load_authored_runtime_settings`: Play defers unowned project files until C#/Rust script claims finalize via `acacia_runtime::finalize_runtime_project_settings`, `offscreen_render` skips unowned project files while refusing unowned player and malformed engine files), and staging `[bundle]` plus `[build.native.<id>]` host outputs |
| `host_inspection` | The host's inspection providers and each session's registry |
| `session`, `live_world`, `world_node`, `node_hierarchy` | `PlaySession`, the running world as the editor reads it, live edits; a world diff saves only the nodes a `NodeWatch` names, and the whole world for a first request, a missed revision, after a script reload or after a failed one |
| `app_stack`, `logs`, `script_command`, `script_reload` | Scripting install, console capture (forwarding optional `frame_number` and `stack_trace` onto `PlayLog`), field commands, reloads |
| `native_play` | Plugin dylib loading and Rust script registration (`native-play`) |
| `clock`, `launch_values` | `ControlledClock`; a session's launch values and the ones it publishes |
| `offscreen_render`, `imported_assets` | Screenshots outside Play and `ImportedAssetHydrator`, which hydrates through an `ArtifactReader` |
| `failed_loads` | `ServedImports`, the import generation a world is served, and the imported assets a world failed to decode |
| `presenter`, `play_setup`, `session_extension`, `play_ui`, `camera_status`, `nav_mesh` | Extension points: `PlayPresenter`, `PlaySetupHook`, `PlaySessionExtension`, `PlayUIProvider`, `CameraDescriber`, `NavMeshBaker` |
| `editor_capture`, `testing` | Project test sessions (`project-tests`); `testing::editor` (`EditorSession` with the start request's import worker) and `EditorCapture` (`editor-project-tests`) |
| `test_support` | Play helpers for tests in and outside this crate |

## Key types

- `RuntimePlayBackend`: built with the engine packages its host links,
  for a client (`new`) or a dedicated server (`new_server`); holds at
  most one `PlaySession` and the providers its host adds. Each
  session's inspection registry is built at `enter` from those and the
  ones the session's plugins register in its world, the profiler among
  them, and is dropped with the session. Registration order is the host's
  providers, then the session world's; the last registration of a domain
  serves it.
- `PlaySession`: one live world with the identity needed to read it back
  into a node file and the state each linked package keeps for it.
- `PlayPresenter`: what opens the device a session draws with, syncs
  compiled project shaders into its world after mounting imports
  (`sync_project_shaders`), shows its frames in the Game View and captures
  them.

## Invariants and decisions

1. Extension points are entries in the editor registry, read with `entries`: a package
   editor crate registers its presenter, setup, session extension, UI provider, camera
   describer or baker, and carrying the package is all the runtime does about it. A bake
   with no baker registered is refused.
2. A session runs the enabled packages that `acacia_engine_packages::engine_package_runs_in_role` gives its role,
   and Play refuses one of them the host does not link. A client host's package brings those
   it requires, so only those the project names are checked; a server host names all it links.
   A server and a client whose `instance.view` is `headless` open no window, graphics device, audio
   output or input device: the window and input crates a server links as libraries register nothing.
   A server's scripts live in `acacia_paths::editor_server_scripts_native_dir`. A session mounts
   imports without dependencies `acacia_engine_packages::RoleAssetTypes` drops for its role, and
   answers direct requests for `OutsideRole` asset types with `NotFound`.
3. A headless client (`acacia_runtime::player_output`) is the player's `Headless` assembly, with no
   presenter, package start, Game View size or frame. With no presenter linked, Play draws nothing.
4. Entry keeps a built player's boot order: launch values, authored
   settings, packages, native plugins, the game's window as the player settings
   describe it on the Game View's screen, C# scripts, the world, then its nodes'
   scripts. A world is checked against the script names and data asset types the
   loaded scripts register. `acacia_runtime::launch_values` orders a given launch
   value before the process environment; `[launch]` of the project comes last.
5. Each tick runs through `update_guarded`: a panicking script ends the session with a reason instead of
   taking the editor down. The runtime alone records the scripts a reload detaches, so a refused reload
   leaves the game running with the scripts it had.
6. Built C# scripts load into a fresh collectible managed context, which is released on Stop.
7. In-process native play is opt-in (`native-play`), because only it puts the script ABI and
   `acacia-script-host` in the dependency closure; the play child enables it.
8. A controlled clock is installed only while play is inactive.
9. After each frame a world notes the served assets whose load failed to decode,
   with the object it read, once per object, as it notes the imported assets a
   hydrator found undecodable; the enter or step that ran the frame
   (`PlayStepResult::failed_loads`), or the offscreen frame
   (`RenderedFrame::failed_loads`), hands them to the editor to import them again
   from source; a `PlayUIProvider` adds the documents it could not decode. An
   instance that does not decode refuses the load with `PlayError::Undecodable`,
   which names it.
10. The world loads through `load_registered_node_file`, as a built player's startup node does: its nodes carry
    the file's `LoadedNodeOwner`. It and every file loaded later follow the start's `NodeLoadPolicy`, there before
    the first plugin; an unknown or refused component of it refuses the start (`offscreen_render` skips it).

## Dependencies

- `acacia-editor-play`, `acacia-editor-protocol`, `acacia-editor-manifest`, `acacia-app`, `acacia-runtime`,
  `acacia-ecs`, `acacia-node`, `acacia-asset`, `acacia-loader`, `acacia-inspection`, `acacia-project`,
  `acacia-engine-packages`, `acacia-script-cs`, `acacia-scripting-core`, `acacia-script-fields`,
  `acacia-scripting-ffi`, `acacia-dylib`, `acacia-spline`, `thiserror`; optional `acacia-script-host`,
  `acacia-test`, `acacia-test-host`, `acacia-editor`.
- Dependents: `acacia-play-child`, `acacia-editor-app` and the package
  editor crates.

## Features

- The Play backend renders offscreen into Game View. The shared runtime keeps its winit backends
  linkable on Linux, and a project's X11, Wayland, decorations and platform accessibility
  switches apply only to its native-window builds. The Play image selects its own codec, effect,
  input-map and parallel runtime features.
- `presentation`: links input, rendering, UI, window and `native-dialogs` through `acacia-runtime`.
  Every host that plays a client turns it on; the image of a dedicated server leaves it off.
- `native-play`: loads project plugin dylibs and registers their Rust
  scripts in process.
- `project-tests`: discovery and `TestHost::App` project test sessions;
  implies `native-play`, `presentation` and `test-support` without linking `acacia-editor`.
- `editor-project-tests`: implies `project-tests` and adds `acacia-editor`, `tempfile`,
  `testing::editor` and `editor_capture` for `TestHost::Editor` authoring sessions.
- `dimension-2d`, `dimension-3d`: forwarded to `acacia-runtime`.
- `test-support`, `import-worker-fixtures`.

## Testing

- `src/tests/`: the backend contract, backend equivalence (with `presentation`), entry hydration and hooks, the role
  a host plays, its nodes and assets, headless games, the loaded world's ownership, stepping, world diffs, live
  authoring, script reloads, native plugins, offscreen render, camera status, inspection, logs, launch values.
- The test project that hosts the script scheduler carries a published editor-target import
  manifest, including when an authoring case edits a separate copy of its fixture project.
- `tests/scripted_play.rs`, `tests/native_live_fields.rs`, `tests/editor_play_native_payload.rs`,
  `tests/presenter_linked.rs`, `tests/integration/`.
- Steps: `fast.editor-runtime-tests`, `fast.editor-runtime-server-tests` (no `presentation`),
  `fast.editor-runtime-plugin-embedded-host`, `fast.test-framework-sessions`, `fast.test-framework-clocks`,
  `coreclr.scripted-play-compile`, `coreclr.scripted-play`, `editor.native-live-fields`,
  `editor.project-tests-enter-hooks`, `editor.project-tests-logs`, `editor.project-tests-native-plugins`,
  `editor.project-tests-authoring`, `isolation.editor-runtime-editor-only-lint`.

## Entry points

- `RuntimePlayBackend::new` or `new_server` with the host's linked packages, then
  `with_inspection_provider` for each domain the session's plugins do not
  register themselves.
- `enable_modifiable_assemblies` from a process's `main`.
