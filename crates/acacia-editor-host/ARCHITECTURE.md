# acacia-editor-host

The frontend-neutral editor runtime around an `EditorSession`: its services and
background workers, the session thread and control socket that let other
processes drive it, the render coordinator behind its viewports, the C# editor
code it loads and the package editors linked into it.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Prepares projects (`prepare_editor`) and builds `EditorServices` from
  `EditorServiceInputs`, reporting `StartupProgress` (Packages, Project,
  Import, World on open; Extensions, Layout in `initialize_extensions`).
- Runs the session thread (`SessionThread` / `SessionHandle`), answering
  queries from snapshots (`SnapshotQueryRouter`), and serves the live control
  socket (`start_control`, `live_routes`) for `acacia-editor-client` and others.
- Coordinates script builds and the Project routes an `acacia` worker does
  (`BuildService`), auto-import (`ImportWatcher`), lighting/navigation bakes and
  background jobs (`BackgroundWorkCoordinator`), Play entry, build gates, Game
  View presentation, per-frame input, World View scheduling
  (`RenderCoordinator`, `WorldView`), thumbnails and model previews.
- Loads C# editor code (`managed_editor`), runs the linked package editors
  (`RustEditor`, `LinkedPackageEditor`), delivers hooks and `EditorEvent`s, and
  keeps every long call, whoever started it, as a run job (`agentic`).

## Layout

| Module | Responsibility |
|---|---|
| `startup`, `launcher`, `project_init`, `project_packages`, `new_project` | Startup preparation (distinguishing `MissingEditorImportManifest` before first import from broken authored renderers), dock setup, the session's launcher, the `acacia` command line that runs the Launcher routes (`CliLauncher`, `run_route`, each run contained by `acacia-process-supervisor` and ended after a deadline), project creation (`NewProjectDraft`, `NewProjectTemplate`), editor build manifest validation and package changes |
| `editor_services`, `background_work`, `project_files`, `logs`, `notifications` | `EditorServices` (`dispatch_package_managed_route` implementing `LiveRouteServices::dispatch_managed_route` without marking menus or windows stale, `take_notifications` drained into `SessionFrame::notifications`, `focus_extension_window` reporting each failure once), `ImportObserver`, `BackgroundWorkCoordinator`, `ProjectFilesWatcher` (OS file watch for `<name>.acaprj`, `.acaciaignore`, settings, lighting profiles, script/plugin sources and recent projects), `LogService` (draining `CollectedLogEntry` with per-entry console event suppression and preserving optional `LogEntry::frame_number` so unstamped tracing lines take the editor frame) and headless `console_tracing_layer`, `NotificationQueue` |
| `session_thread`, `snapshot_queries` | `SessionThread`, `SessionHandle` (`wait_until_stopped` blocks headless hosts on board wakes and idle deadlines), `SessionReply`, `SnapshotQueryRouter`; `SessionFrame::close_requested` hands a request to close to the frontend of an editor with a window |
| `live_routes`, `live_response` | `live_routes` serves a route by its scope, on the session, in the services (including `CommandsRoute` for `Commands.*` across C#, linked Rust, and native providers without requiring C# loaded, syncing live managed declaration revisions and evaluating owning-provider validators against present state, with live C# `EditorCommandRegistry.*` routed through the host), from the board, in loaded C# editor code or, for a Project route whose work or arguments no crate linked here handles, in an `acacia` worker (`ControlRoute`); a headless editor refuses the Window scope |
| `builds`, `script_build`, `play_builds`, `play_runtime`, `play_presentation`, `play_input` | `BuildService` and its workers, the `BuildRoles` a build or a check of the builds is about, `RouteRunner` (`builds::route_runner`) running a Project route in an `acacia` process among them; the play build gate; Play actions, Game View presentation, device forwarding |
| `render_coordinator`, `world_view`, `scene_view_mode` | Surface scheduling, readback, World View surfaces (`take_render_pipeline_diagnostics` drained to `"rendering"` console warnings on tick) and their imports (`WorldViewImportStore`, keeping failed decodes, node instances via `canonicalize_project_node_file`), 2D/3D scene mode |
| `viewport_contract`, `viewport_input`, `viewport_preview`, `viewport_startup`, `thumbnails`, `image_cache`, `sprite_preview`, `model_thumbnails`, `model_meshes`, `model_assets` | Viewport surface contract (`WorldView2d::pixels_per_unit`), input (a key or a composition that began in one game of Play, or a key the editor took, does nothing in the next), previews and startup; `EditorServices`-owned `ThumbnailCache` (each cache of an image kind bounded in bytes by `image_cache`, least recently used out first, and a dropped model render drawn again once its tile shows; reusing `acacia_editor::thumbnails` and Sprite 9-slice/pivot guide scaling) and `ModelThumbnails` (async browser poll plus synchronous `render_now` for `Assets.GetPreview`) and model data for tools |
| `import_watcher`, `lighting_bakes`, `navigation_bakes` | Auto-import (one batch per burst of saves, filtering by `.acaciaignore` and reconciling live when edited, propagating Stage 2 downstream material changes, syncing root `CompiledAssetDiagnostic`s, and keeping `<name>.acaprj` reloads owed across imports and transient read errors), failed-load retry from source (`EditorServices::request_failed_load_retry`, `EditorSession::take_failed_loads`, `RenderCoordinator::take_failed_loads`, once per object a session), and bakes, as background jobs; `EditorServices::start_asset_import`, `start_stale_asset_import` and `stop_asset_editing` import on the watcher's worker, at once only without one, each as one undo step |
| `managed_editor`, `editor_events`, `extension_hooks` | Editor code loading, declarations, gizmos, tools, graph extensions, hooks (`CodeLoadReason` is `Initial` on the first load of a project's own code since opening, including after an initial compile-error built-in session, and `Reload` on later loads including post-fallback recovery; `CodeUnloadReason` is `Reload` when replacing and `Shutdown` on close or project switch), events (per-kind subscription tracking across C# `live_host::set_event_subscriptions`, Rust `LinkedEditors::subscribed_events` and native plugins gates observation, O(N) map-based `HierarchyChanged` diffs, payload construction, Play/Remote inspection, serialization and dispatch, while authoring changes still refresh menus and windows; `WorldChanged` tracks `world_document_generation` so reloads/reverts report equal paths and full remove+add without breaking Save As; `UndoChanged` snapshots `can_undo`/`can_redo`/labels from the observed session before handlers run; dynamic subscribe seeds cursors only when no subscriber existed for that kind so backlog is never replayed without dropping pending entries for existing subscribers; `ConsoleEntryReceived` reads monotonic console sequences with timestamp, frame and stack trace, suppressing both direct pushes and `acacia_console::SuppressedLogScope`-marked `tracing`/`Debug.Log` entries from `ConsoleEntryReceived` handlers or delivery failures across drains while still raising same-tick entries from other threads or code; `ProfilerFrameReceived` streams active viewport/Play/Remote targets via `profiler_frame_value` whether or not the Profiler panel is open and wakes `SessionThread` on Remote only while subscribed; diagnostic streams alone do not invalidate menu validators or refresh windows, while handler writes still set `take_managed_refresh`) and the commands of custom undo steps (`ManagedCustomOperations`); each session tick runs the C# code's delayed calls and `EditorApplication.Update` handlers and resumes its awaits, on the session thread that owns the code, in the host scope (`EditorServices::tick_editor_code`), and its answer (`EditorCodeTick`) says whether an update handler is added and whether posted work past the tick's cap of 64 is still due, which has the session thread tick again at once; the code calls the host (`live_host::wake_session`) for each delayed call, update handler and post it queues and (`live_host::refresh_session`) for each write C# serves itself, which sets the session's refresh flag and wakes the session thread that loaded it, so a session whose code has nothing queued rests and an idle `Update` handler forces no refresh; runtime C# registrations and disposals advance `declaration_revision` in the window snapshot, prompting `refresh_managed_windows` to re-read and validate the managed document, recompose linked and native declarations and refresh panels, tools, overlays and preview providers (a failed composition is reported once per revision while keeping the last good declarations until a later revision composes); to unload that code, for a reload or a shutdown, its session cancels `EditorApplication.Stopping` and runs what resumes for the cancel grace of `agentic::jobs` (`CANCEL_GRACE`, which `managed_editor::paths` hands it), runs the unload hooks, captures open windows' state, cuts off pending work with a Console warning, and unloads the code; `managed_editor::window_state::store` owns `window-state.bin` and its single version-0 `AEWE` entry codec for both `Linked` and `CoreClr` providers (exchanging C# window states in memory across `EditorPluginBootstrap`), quarantining envelope-corrupt files aside and isolating per-entry validation and duplicate-id errors per provider; candidate validation has no side effects, providers follow one host order (`ExtensionProvider::CODE_START_ORDER` `[CoreClr, Linked]` on start and `CODE_STOP_ORDER` `[Linked, CoreClr]` on reload, fallback, and shutdown) with native plugins replaced only while zero editor code runs, build processors and asset postprocessors run in one host loop sorted by `(order, provider)` across providers using required single-processor selectors (`ManagedProviderCode`, fail-fast on preprocess, continue-and-collect on postprocess and asset postprocess), and any reload failure once stop begins (`before_stop`) falls back to built-in declarations with a Console error and notification while keeping unloaded extension tabs dormant in the dock |
| `agentic` | The run jobs and their board: `run` submissions, and one run for each session job the editor UI, C# or the editor itself started (`agentic::jobs::adopt`), with that job's label, progress, message and end, and a `job.progress` event each time progress or message changes while it runs; a `run` step follows the work its route starts (`live_routes::RouteWork`) and ends with its result, while other code that calls the route (`RouteCaller::Code`) gets the run job's id at once; the session shows every one in the Tasks panel (`EditorSession::run_jobs`) under the id `observe` takes; the board, the bounds of results and the job records are `acacia-editor-protocol`'s `jobs`, which `agentic::board` feeds from the session; an `acacia` worker writes the record of the run whose id it is handed; `agentic::builtin` answers the built-in tools (cancel, artifact, status and close) from the board; `acacia-editor-protocol`'s `Access` says what the caller of a `run` reaches |
| `dock_windows`, `project_window`, `document_workflow`, `presentation` | Floating windows, project windows (each an editor started through `Acacia.Launcher.Editor.Start`, run by `acacia` as a child process whose exit wakes the session; a project any editor has open is refused), document save decisions, `PresentationProvider`, editor DOM proxy/forwarder (`EditorDomProxy`, `EditorDomForward`, `EditorDomForwarder`, `EditorElementImage`, `apply_editor_dom_ops` including RGBA8 element images recorded via `Acacia.Editor.Window.UI.SetElementImage`): the session thread holds each presented canvas's mount, authored ids, declared bindings and collections, and element placements (box, scroll offset), sent again only when one of them changes; it refuses a write that is certain to fail (`presentation/check.rs`), and the replay logs one that fails there with its surface owner from the world's canvas maps; the proxy warns, with a count, of the UI events it drops: the oldest past its cap, and those it cannot decode |
| `profiler_projection`, `profiler_metrics_projection`, `frame_diagnostics`, `game_view_metrics`, `route_samples` | Profiler rows and frame metrics; one sample request per host route (`route-samples`) |

## Key types

- `PlayerBuild`: one `Acacia.Project.Build` with its `RuntimeRole`, run between
  the build hooks for a `BuildReport`; only editor code that asks to wait blocks
  for it. Editor code that calls a worker route that is no job always waits.
- `SessionHandle`: a `Send + Sync + Clone` handle of a query router and one
  channel; each mutating route is one message with a private reply.
- `RenderCoordinator`: sole owner of the engine-backed render surfaces and their scheduling; clones share it. It keeps the authored world each view shows
  (`shown_worlds`): an edit of names, active states, transforms and component values alone goes through `WorldView::edit_nodes`, any other, and one a view refuses, reloads the world in both views.
- `EditorServices`: the shared session and its workers, for one frontend.
- `NewProjectDraft`: form state and preview; a relative parent uses the cwd.
- `BuildService`: the one lease of script builds and worker routes, workers, cancels and joins, and what is built
  after the job Play waits for; each stage or line is a job's progress, and a script build's warning a console
  warning of its own, shown however the build ends. A script build makes the client's half first.
- Error enums per area: `WorldViewError`, `RenderCoordinatorError`,
  `ViewportPreviewError`, `ViewportSourceStampError`, `ViewportStartupError`,
  `ViewportViewModeError`, `FrameEncodeError`, `LightingBakeError`,
  `ProjectOpenError`, `EditorStartupError`, `ProjectPackagesError`,
  `NewProjectValidationError`, `WorldOpenPathError`, `PlayBuildGateError`,
  `ExitPlayError`, `ScriptReloadError`, `EditorServicesInitError`,
  `ExtensionServiceError`, `ExtensionLookupError`, `RustEditorCallError`,
  `EditorCodeError`, `BuildPreprocessError`, `GizmoDrawError`, `PresentationError`.

## Invariants and decisions

1. In-process queries use `SnapshotQueryRouter` (no `EditorSession` path), and
   `observe` and the `off_thread` routes use the board: all answer while busy.
   The socket (`SessionHandle::start_control`) takes only `list`, `run`, `observe`.
2. A command's snapshot is published before its reply, so a later query sees it.
3. The session thread owns every mutation and the final drop; with `run_frames` it ticks only after a message,
   a wake through its inbox (logs, file events, launcher or child-editor completions, thumbnails, close, C# editor work, remote inspection)
   or work a tick left due. It publishes when a step changed the session, in Play too; a shown change raises `revision`.
4. Control connections run side by side, each answered in order, bounded in
   count and line length; a client that stops reading never pins shutdown.
5. World Views register only when linked and `acacia-rendering` is on. Headless,
   `initialize_renderers` starts them (project root set before import mount) and
   offscreen open hands thumbnails to `BackgroundWorkCoordinator`, reflecting no
   open project twice. No lighting package, no light bake.
6. The play child opens no devices, so the editor reads the devices a package
   names and forwards them only while Play runs.
7. Rust editor code is only the linked package editors (`ExtensionProvider::Linked`): a project's editor code is C#.
   A Rust editor hook keeps a token, calls it only on its session thread, and fails once its code unloads.
8. The window's Play checks both compiled halves, C# and Rust, of each role its plan starts and asks about an old one.
   Every Play entry, a route's too, first builds what a game of its plan lacks (`PlayPresentation::enter_or_build`).
   A script build during Play covers the roles that run (`BuildRoles::in_use`); no game reloads before all of it ends.
9. One viewport palette: extensions (`WorldViewInfo::palette`) and 3D guides
   use `ViewportPalette`; 3D guides draw only while `WorldViewGuidePainter::shows` their `GizmoKind`.
10. `WorldView::set_selection` mirrors the host's node selection in its order,
    active node last (`world_view::view_selection`); 3D guides and extensions
    (`WorldViewContext::selection`) see the same selection.
11. Left press order (`EditorServices::world_pointer`): declarative `ToolHandle`s
    (start-anchored `acacia-gizmos` drags, `SnapSettings`/`pixel_snap_2d`,
    `AbortableOperationScope` commit or `Cancelled` rollback, 2D/3D isolation),
    tool `OnPointer` (none with Alt or mid-drag; capture holds events to Up),
    orientation widget, light handles, anchor gizmo, extensions, gizmo, picking.
    Widget press orbits; release within `CLICK_SLOP` of an axis calls `align_view`.
12. Light drags preview and commit once via `set_node_component_field`.
    Extension (`DragMode::Extension`) and gizmo (`gizmo_moved`) drags go to
    their `ViewportGestureProvider` (`WorldViewGesture`). Escape reverts a
    light or gizmo; other buttons do nothing meanwhile. A declared tool that
    takes Escape stays active; one that ignores it leaves for Select.
13. Left press on empty space or with Select picks on release; past
    `CLICK_SLOP` it marquees `WorldView::nodes_in_rect` via `select_nodes`
    (Shift adds, Command/Control removes; Escape drops the marquee).
14. Extensions read the snapshot's package views (`sync_snapshot`, from
    `sync_authoring_viewport_preview`) and draw in render-buffer pixels;
    `WorldViewProjection::screen_point` places world points in 2D and 3D.
15. No Launcher route or launcher code here: the project list and other editors
    are reached by running `acacia` (`CliLauncher`); tests get a fake, or none.
16. Script routes obey scope and the `agent` mark as engine routes do; an agent
    reaches only marked ones. A refused step refuses its batch before any runs.

## Dependencies

- `acacia-editor`, `acacia-fs` (`watch`), `acacia-gizmos` (`authoring`),
  `acacia-gpu`, `acacia-editor-protocol`, `acacia-editor-theme`,
  `acacia-editor-manifest`, `acacia-editor-rs`, `acacia-import`,
  `acacia-project`, `acacia-scripting-build`, `acacia-script-cs`,
  `acacia-script-manifest`, `acacia-scripting-tools`, `acacia-runtime`,
  `acacia-ui-api` (`ecs`), `acacia-ui-mount`, `acacia-events`, `acacia-render`,
  `acacia-spline`, `acacia-window`, optional `acacia-editor-test-support`.
- Dependents: `acacia-editor-app`, `acacia-editor-cli`, package editor crates.

## Features

- The manifest provides input settings and packed node reference decoding.
- `test-support`: live package editor fixtures; `route-samples`: route fixtures; `benchmarks`: `scripting_bench`,
  session latency, shutdown, `benches/editor_host.rs` and `benches/editor_scripting_{host,managed}.rs`; `acacia-agent`; `import-worker-fixtures`.

## Testing

- `src/tests/`: session thread, route snapshots, control, builds, declaration
  reload, managed editor (`acacia-paths`), render ticks, capture, import
  watcher, play gates, presentation, profiler metrics, world views, gizmos,
  light handle, overlays, settings, file selection, and linked package
  editors: every extension kind, run from `acacia-package-editor-fixture`.
- `tests/integration/editor_ui_play_imports.rs`: UI reload into Play.
- Steps: `breadth.acacia-editor-host`, `fast.editor-host-tests`, `editor.host-play-imports`,
  `editor.declaration-reload`, `isolation.editor-host-cli-lint`,
  `isolation.editor-host-ui-lint`, `formal.reachability.benchmark-workloads`.

## Entry points

- `SessionThread::spawn_services` with `EditorServices`: `prepare_editor` and
  `EditorServices::new` in the windowed editor, `EditorServices::headless`
  (subscribed to `logs::console_tracing_layer`) in the headless host.
- `SessionThread::spawn` for a bare session (internal replay); `start_control` for the live socket.
