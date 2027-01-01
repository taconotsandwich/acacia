# acacia-editor

The editor core: the authoring session that owns an open project, its worlds, assets, selection,
undo history, jobs, previews and play state; the host that serves the routes that need only that
session; and the panel snapshot every editor surface reads.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Owns one authoring session (`EditorSession`): project open/replace, world/node edits, asset
  create/import/rename/delete, settings, scripts, builds, jobs, previews, play and remote inspection.
- Reports Project, Import (per asset) and World steps on open
  (`project::open_project_into_state_with_progress`); `EditorSession::from_project` wraps the state.
  Opening takes the import worker (or `None` for installed) and keeps it across refreshes and replaces.
- Serves routes: `EditorHost` validates each `EditorHostRequest` against
  its `RouteSpec`, dispatches it to the session and publishes the result.
  A bare session has no route for builds, script reloads and built-in tools.
- Publishes the session as an `EditorPanelSnapshot` through a `SnapshotHandle` other threads read;
  the Tasks panel shows its `run_jobs` (`RunJobSnapshot`), others the game `follow_inspection_session` saw last
  (`wake_on_remote_inspection` hands the host's waker to remote inspection transports).
- Records undoable commands with an `EditorTransactionId`; journals file moves, every asset creation
  (`create_project_assets_journaled`, which settles import diagnostics as an import does) and rewrites
  (`rewrite_project_assets_journaled`) so undo/redo restore exact bytes and IDs, warning in the Console on
  move or delete; a mid-way failure restores every file. Folders and effective imports step through editor
  trash, batched imports at outermost stop, background imports while replaying from base
  (`apply_requested_import`); custom steps run loaded extension code's `CustomOperationCommands`, dropped on unload.
- Holds editor view state apart from widgets (`EditorPresentation`) and the dock (`dock`).
- Defines the seams package editor crates register into (`package`) and serves
  their routes (`PackageRouteHandler`). `acacia-editor-ffi` exports the C ABI.

## Layout

| Module | Responsibility |
|---|---|
| `session` | `EditorSession` (`viewport_snapping`, `world_document_generation`, `can_undo`/`can_redo`/`next_undo_label`/`next_redo_label`, `AbortableOperationScope` commit/abort, `set_asset_import_diagnostic`, `sync_compiled_asset_diagnostics`), `EditorCommandResult`, `EditorRefreshHint`, the games of Play (`PlayInstanceStatus`, `PlayAwaitedValue`), the plans it can start (`PlayPlans` of `PlayPlanOption`s, in every snapshot), domain errors (`SessionPlayError`, `SessionPlanError`, `PlayInstanceError`, `FrameSlotExportError`, `PlayKeyError`, `ProfilerInspectionError`, `RemoteInspectionError`, `ComponentEditorHookError`, `ComponentManifestRefreshError`, `PackageReloadError`); one file or folder per domain under `src/session/` |
| `host` | `EditorHost`, route dispatch, query answers from the snapshot, `viewport_snap_settings`, `package_routes` (`LiveRouteServices::dispatch_managed_route`, `forward_managed_route`, `with_viewport_world`, `project_path`), `route_args` (every integer argument is read exactly through `host_integer`, `integer_arg`, `optional_integer_arg` or, with its range, `optional_integer_arg_in`, or refused: never wrapped, truncated, saturated or clamped); route areas in `src/host/routes/` |
| `state` | `EditorState` (`world_document_generation` advancing on open, reload, revert, close, and project switch while unchanged across Save As), `EditorPanelSnapshot`, `Revised`, `SnapshotHandle`, `ToolActivationError`, `ConsoleEntry` (records UTC arrival `timestamp`, optional `frame`, and optional `stack_trace`; `EditorState::push_console_entry` stamps `console_frame` only when `frame` is `None` and records suppressed sequences while `ConsoleEntryReceived` handlers run); a field value outside the range of its integer or f32-backed field is refused when written; a component added or reset leaves a field that declares no default out of its table, which is unset (an unset enum shows `"Not set"` and clears back to omitted when set to `""`; a table that declares no default is a group of settings with a row of its own above theirs, which shows `"Not set"` or `"Set"`, clears the same way and takes its settings' defaults when set to `"Set"`, and whose settings show no value while it is unset); only a node instance stores an empty value there, to clear what its source sets |
| `project` | Project files: asset documents, lifecycle (skipping `.acaciaignore` matches on discovery and hiding ignored entries from editor listings while preserving their registry entries), registry, import settings (reconciling managed bindings and honoring `ImporterSettingField` label, tooltip and hidden metadata), builds (`RouteWorker` runs a Project route in an `acacia` process; `resolve_acacia_binary` finds that program), scripts, whether a role's compiled scripts and plugins are out of date (`script_build_state`, `native_plugin_build_state`), settings tables, the edit journal; a path a project's files name (startup world, world document, asset write, move or rename target) passes `acacia_paths::project_relative` before it is read or written (`EditorProjectError::InvalidProjectRelativePath`) |
| `presentation`, `panels`, `viewport` | View state (`BuildTargetError`, `GameViewError`, `GameViewScale::IntegerFit`, `pixel_snap_2d`), the Console's filters by level and by game (`LogPanel`, kept while nothing it shows changes, `LogGame`), what the role the Hierarchy is viewed as does not load (`role_view`: asks `AuthoringComponents::outside_role`, the rule a build and Play filter by, again only after the role, the world or the project's packages change), panel descriptors and availability, viewport surface types |
| `dock` | Layout model, solver, minimum and maximum sizes, panel registry, persistence (keeping unloaded non-builtin extension tabs dormant without floating OS windows until loaded) and controller |
| `package` | Package seams: file facts, asset kinds, asset creation, previews, thumbnails, transforms, inspectors, viewport gestures, Play presets (`PlayPreset`, with `PresetCounts` of servers, clients and bots), lifecycle hooks |
| `protocol` | Refresh hints, `normalize_snapshot`, the session replay log (`SessionReplayError`) |
| `launcher` | `SessionLauncher`, `RecentProjectEntry`, and the session's pruning and clearing of the recent projects |
| `data_fields`, `material_fields`, `settings_fields`, `editor_preferences` | Inspector field descriptors for data, materials, settings (`SettingsValueError`, including provider defaults resolved under authored files) and preferences |
| `asset_tree`, `project_paths`, `authoring_source`, `thumbnails`, `project_capabilities` | Path math, node asset reading (`NodeAssetReadError`), thumbnail decoding and preview wire encoding, per-project panel and build target availability (`ManifestError`) |
| `play`, `test_play_backend`, `test_play_project` | Re-exports `acacia-editor-play`; with `test-support`, a play backend that runs no game, and on Unix a project whose games a session plays in real children |

## Key types

- `EditorSession`: the single owner of authoring state; the workspace domain swaps state, import
  service and file history together when a project is replaced, and the editor lock with them
  through its `project::ProjectLock`; a bare session takes no lock.
- `EditorHost`: a stateless dispatcher over a session; `SnapshotHandle`: a versioned shared slot holding the latest `EditorPanelSnapshot`.
- `Revised`: a shared value with a revision, copied on edit; snapshots and undo steps share `nodes`
  (each node shared on its own, so an edit copies the nodes it changes) and `assets` through it, and a snapshot shares the state's node instance expansion.
  `AuthoredWorld` keeps the open world's nodes the same way and tells which ones a later world only moved, renamed, turned on or off or gave other component values (`edits_since`).
- `SessionLauncher`: the launcher's project list as a session calls it (`with_launcher`,
  `wake_on_launcher`, `take_launcher_updates`): names `recents_file` and reads or forgets recents
  without blocking. The editor serves no Launcher route; without a launcher, no list.

## Invariants and decisions

1. A query route is answered from the published snapshot without reaching the session's route
   table; every other route runs on the session and publishes.
2. Before any host surface runs a route, `validate_request_spec` checks its api, argument shape and
   that `EditorHost::serves` it.
3. Readers share the snapshot by `Arc`; a command reads ids, nodes and assets from `EditorState`.
   Every publish raises the version, so a Play step publishes only a snapshot unlike the last one.
4. A fresh `EditorTransactionId` is generated per undoable command; labels never correlate history. The undo history holds at most
   256 MiB (`EditorCommand::held_bytes` and the files its journals keep) and drops its oldest steps past it, the newest never.
   Selection history stores the ordered set of selected nodes, including changes that keep the active node; renaming a node by id leaves it alone. When Play
   ends its running nodes leave every stored selection, and one that lost its active node makes the first one left active.
5. A journaled file rewrite refuses to replay unless the file still holds the bytes the operation
   left, so external edits are never overwritten. In an open operation scope, `OperationHistory`
   coalesces pure rewrites between create/move/delete barriers (folding nested scopes into the
   outermost, keeping first before and latest after bytes, eliding unchanged files and empty scopes)
   so undo, redo and `abort_operation_scope` / `abort_operation_scope_id` write each touched file once per run. A file move may change case only.
6. Package seams and package routes are editor registry entries; core code names no package, and
   lookups keep package order.
7. Previews have owners, and the session tears them down when a document closes, an asset is replaced,
   the project switches or Play starts or stops; preview ids are never reused.
8. `PlaySessionState` belongs to the session alone. `PlayDomain` holds Play, each `PlayInstance` one
   game and its backend, started from a `GameStart` and told what not to load. Every game pauses,
   steps, reloads and stops; input, edits of what it loads and an inspection that names no game go to
   the focused one. A game that loses the focus lets go of its keys and its composition; nodes the
   next one holds stay selected. A headless game, as every server is, hears nothing of the Game View
   and has no picture. A navmesh bakes in a client beside a server. Play ends with an essential game
   or the last. A game's `ConsoleEntry` names it. `play_published_values` holds the newest values of a
   game until Play ends; they can be secrets, so nothing logs or shows them. Play builds run outside
   IPC deadlines, with feature-specific images for projects without Rust scripts. Failed loads of a
   game or editor code (`EditorState::report_failed_load`) reach the host through `take_failed_loads`.
9. The editor builds managed scripts through `Acacia.Sdk` (from the bundled or packed local NuGet source) with the
   source generator and weaver of `acacia_paths::ManagedToolSource`, which only a checkout builds, against the
   engine built for the project's package set (a server's scripts: for the part a server runs), or the one
   `ACACIA_ENGINE_DIR` names, into the roots `acacia-scripting-build` names for their settings (holding each root's
   lock, also while a checkout's weaver runs; a canceled build stops waiting for it), and reports the engine build
   and the script compile as build stages. It keeps the project's generated `NuGet.Config` (`DotnetSdk::with_project_acacia_sdk_source`); a user's
   own is a `ScriptBuildProgress::Warning`, a console warning of its own however the build ends. Those roots sit in
   the output root of `acacia_paths::engine_source_root`, the one engine source every build, tool lookup and
   managed importer fallback reads, so an install's snapshot is never written; a source without one fails the build
   (`EditorProjectError::Paths`). Each role has the assembly list (read by `read_metadata_assembly_list`) and
   metadata folder `acacia-paths` names. The editor, its managed importer loader (`pin_managed_importers`; without
   a usable list a project opens without them) and App-host project test builds read the client's; a server's build
   changes no editor state and compiles no script with `ACACIA_EDITOR` or `Acacia.Editor`.
10. Multi-node inspection (`InspectorPanel` and `Inspect(nodes)`) intersects shared components and
    scripts by descriptor identity, collapses differing field values to `"-"`, and commits
    multi-target field edits, node actions (including Add Component) and `SetValue` on `nodes` as one
    undo step that preserves the multi-selection; `SetValue` and `ArrayEdit` never select. Custom
    component editors and field drawers that support multi-edit get a section listing every selected
    node; the others get none, and their rows stay read-only under multi-selection.
11. Play starts a plan: the editor's, the project's or the `PlayPreset` of a package the project
    enables; the first to use a name has it. A plan is refused before any of its games starts;
    `play_roles` names the roles whose builds it needs. A game starts in the world its plan
    names, a server without one in `[build].server_startup_world`, any other in the open document,
    which also stands for its own file, unsaved changes included. A game that refers to a published
    value starts in the step that finds it, and 30 seconds of unpaused Play without it end Play. The
    chosen plan and the presets' numbers are the editor's own state for the project. A snapshot's
    plans follow its `<name>.acaprj` manifest as that changes, and one that cannot be read leaves "Client".

## Dependencies

- `acacia-editor-protocol`, `acacia-editor-play`, `acacia-editor-theme`, `acacia-api-desc`,
  `acacia-api-manifest`, `acacia-app`, `acacia-asset`, `acacia-node` (packed references), `acacia-ecs`,
  `acacia-import` (`acacia-rendering`, `acacia-ui`, `shader-compiler`), `acacia-project`,
  `acacia-engine-packages`, `acacia-script-manifest`, `acacia-scripting-build`, `acacia-script-fields`,
  `acacia-inspection`, `acacia-profiler`, `acacia-render`, `acacia-ui-controls`, `acacia-pkg`,
  `acacia-fs`, `acacia-paths`, `toml_edit`, `image`.
- Dependents: `acacia-editor-ffi`, `acacia-editor-host`, `acacia-editor-app`, `acacia-editor-cli`,
  `acacia-editor-runtime` and the package editor crates.

## Features

- `test-support`: panel snapshot counting, comparable responses, the Play fixtures and the create-step
  proof (`assert_creation_is_one_undo_step`) the package editors and `acacia-play-child` test against.
- `dimension-2d`, `dimension-3d` (`acacia-ecs`); `import-worker-fixtures`, `rendering3d-fixtures` (`acacia-import`).

## Testing

- `src/tests/`: host routes, session domains, state, project files and the startup steps a project
  open reports, dock, panels, presentation, protocol replay and field descriptors.
- `tests/integration/`: authored renderer document compilation, control parity, headless panel
  consumers and Game View custom sizes, scale and persistence.
- Steps: `fast.editor-tests`, `isolation.editor-default-check`, `isolation.editor-only-lint`,
  `replay.protocol-unit`, `animation.preview.play-exit.{every-preview,dead-run}`.

## Entry points

- `EditorSession::default` and `EditorHost::new` with `dispatch` or `dispatch_json`, from every composition root.
- `install_play_backend` and `send_play_key_text` for the Game View.
