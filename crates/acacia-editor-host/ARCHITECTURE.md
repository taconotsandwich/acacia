# acacia-editor-host

The frontend-neutral editor runtime around an `EditorSession`: its
services and background workers, the session thread and control socket
that let other processes drive it, the render coordinator behind its
viewports, and the managed and Rust editor code it loads.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Prepares a project (`prepare_editor`) and builds services (`EditorServices`
  from `EditorServiceInputs`), reporting `StartupProgress` steps: Packages,
  Project, Import and World during open, Extensions and Layout in
  `initialize_extensions`.
- Runs the session on its own thread (`SessionThread` / `SessionHandle`),
  answering queries from snapshots on the caller (`SnapshotQueryRouter`).
- Serves the live control socket (`control`) and live routes (`live_routes`)
  for `acacia-editor-mcp` and NDJSON clients.
- Coordinates script, player and platform builds (`BuildService`),
  auto-import (`ImportWatcher`), lighting and navigation bakes and other
  background work (`BackgroundWorkCoordinator`).
- Drives Play from the editor side: entry, build gates, presentation in
  the Game View and per-frame device input forwarded to the play child.
- Schedules the World View surfaces (`RenderCoordinator`, `WorldView`)
  and prepares thumbnails and model previews.
- Loads editor code (`managed_editor`, `RustEditor`): CoreCLR, Rust
  images and linked package editors (matching SDK plugins and
  `LinkedPackageEditor` entries), and delivers hooks and `EditorEvent`s.
- Runs the jobs of the agentic tools on a shared board (`agentic`).

## Layout

| Module | Responsibility |
|---|---|
| `startup`, `project_init`, `project_packages`, `new_project` | Startup preparation, dock setup, project creation (`NewProjectDraft`, `NewProjectTemplate`), editor build manifest validation and package changes |
| `editor_services`, `background_work`, `logs`, `notifications` | `EditorServices`, `ImportObserver`, `BackgroundWorkCoordinator`, `LogService` and headless `console_tracing_layer`, `NotificationQueue` |
| `session_thread`, `snapshot_queries` | `SessionThread`, `SessionHandle`, `SessionReply`, `SnapshotQueryRouter` |
| `control`, `live_routes`, `live_response` | Unix socket server with `ControlLimits` and `ControlGuard`; `ControlRoute` |
| `builds`, `script_build`, `play_builds` | `BuildService` and its workers; the play build gate |
| `play_runtime`, `play_presentation`, `play_input` | Play actions, Game View presentation, device forwarding |
| `render_coordinator`, `world_view`, `scene_view_mode` | Surface scheduling, readback, World View surfaces and the imports they read (`WorldViewImportStore`, keeping the loads that did not decode, node instances through `canonicalize_project_node_file` included), the 2D or 3D scene mode |
| `viewport_contract`, `viewport_input`, `viewport_preview`, `viewport_startup` | Viewport surface contract, input, previews and startup |
| `thumbnails`, `model_thumbnails`, `model_meshes`, `model_assets` | Asset previews and model data for tools |
| `import_watcher`, `lighting_bakes`, `navigation_bakes` | Auto-import (propagating Stage 2 downstream material changes and syncing root `CompiledAssetDiagnostic`s), failed-load retry from source (`EditorServices::request_failed_load_retry`, `EditorSession::take_failed_loads`, `RenderCoordinator::take_failed_loads`, once per object a session), and bakes, as background jobs |
| `managed_editor`, `editor_events`, `extension_hooks` | Editor code loading, declarations, gizmos, tools, hooks and events |
| `agentic` | The jobs board, job store and outputs |
| `dock_windows`, `project_window`, `document_workflow`, `presentation` | Floating windows, project windows, document save decisions, `PresentationProvider` |
| `profiler_projection`, `profiler_metrics_projection`, `frame_diagnostics`, `game_view_metrics` | Profiler rows and frame metrics |
| `route_samples` | One sample request per host route (`route-samples`) |

## Key types

- `SessionHandle`: a `Send + Sync + Clone` handle of a query router and
  one channel; each mutating route is one message with a private reply.
- `RenderCoordinator`: sole owner of the engine-backed render surfaces
  and their scheduling; clones share it.
- `EditorServices`: the shared session and its workers, for one frontend.
- `NewProjectDraft`: editor form state and the destination preview. A
  relative parent is resolved against the process working directory.
- `BuildService`: the exclusive build lease, workers, cancels and joins.
- Error enums per area: `WorldViewError`, `RenderCoordinatorError`,
  `ViewportPreviewError`, `ViewportSourceStampError`, `ViewportStartupError`,
  `ViewportViewModeError`, `FrameEncodeError`, `LightingBakeError`,
  `ProjectOpenError`, `EditorStartupError`, `ProjectPackagesError`,
  `NewProjectValidationError`, `WorldOpenPathError`, `PlayBuildGateError`,
  `ExitPlayError`, `ScriptReloadError`, `EditorServicesInitError`,
  `ExtensionServiceError`, `ExtensionLookupError`, `RustEditorCallError`,
  `EditorCodeError`, `BuildPreprocessError`, `GizmoDrawError`,
  `PresentationError`.

## Invariants and decisions

1. A query route never reaches the session: `SnapshotQueryRouter` holds
   no path to an `EditorSession`, so it can answer while the session is
   busy and cannot disturb it.
2. The session publishes its snapshot before a reply is sent, so a query
   issued after a command's reply observes that command.
3. The session thread owns every mutation and the final drop; with
   `run_frames` it also ticks surfaces and background work between
   messages and raises `revision` when something shown changes.
4. Control connections run side by side, each answered in order;
   connection count and line length are bounded, and a client that
   stops reading never pins shutdown.
5. World Views are registered only when the composition root links them
   and the project enables `acacia-rendering`; requests needing one answer
   accordingly. `EditorServices::headless` initializes views through
   `initialize_renderers` (project root set before import mount), and
   offscreen open hands thumbnails to `BackgroundWorkCoordinator` without
   reflecting open projects twice. No lighting package, no light bake.
6. The play child opens no devices, so the editor reads the devices a
   package names and forwards them only while Play runs.
7. A Rust editor hook keeps a token, not the editor, calls it only on
   the session thread that bound it, and fails once its code unloads.
8. Both compiled halves of a project, C# and Rust, are checked on every
   Play entry, including a feature-specific image without Rust scripts.
9. The viewport has one set of colors: extensions read
   `WorldViewInfo::palette`, the 3D guides take it too, and script gizmo
   shapes with no color of their own, such as `Axes`, draw from the
   theme's `ViewportPalette`. 3D guides of a `GizmoKind` draw only while
   `WorldViewGuidePainter::shows` it.
10. `WorldView::set_selection` mirrors the host's node selection in its
    order, active node last (`world_view::view_selection`); the 3D guides
    and extensions (`WorldViewContext::selection`) see the same selection.
11. A left press goes, in order, to the orientation widget, the selected
    light's handles (`world_view::light_handles`), the move gizmo an
    extension places (`gizmo_anchor`, `DragMode::Anchor`), the extensions
    (`WorldView::extension_pointer`), the gizmo and picking. A widget press
    (`WorldView::orientation_at`) orbits; a release within `CLICK_SLOP` of
    an axis disc turns the view down it (`WorldView::align_view`).
12. A light drag previews in the view; a left release writes the field
    once through `set_node_component_field`. Drags of an extension's press
    (`DragMode::Extension`) or placed gizmo (`gizmo_moved`) go to it, and
    its package's `ViewportGestureProvider` applies its `WorldViewGesture`.
    Escape puts a light or gizmo back; other buttons do nothing meanwhile.
13. A left press on empty space, or with the Select tool, picks on
    release; dragged past `CLICK_SLOP` it shows a marquee and selects
    `WorldView::nodes_in_rect` through `select_nodes`: Shift adds, Command
    (Control off macOS) removes. Escape drops the marquee.
14. Extensions read the snapshot's package views (`sync_snapshot`, from
    `sync_authoring_viewport_preview`) and draw in render-buffer pixels;
    `WorldViewProjection::screen_point` places world points in 2D and 3D.

## Dependencies

- `acacia-editor`, `acacia-editor-protocol`, `acacia-editor-theme`,
  `acacia-editor-manifest`, `acacia-editor-rs` (`host`), `acacia-import`,
  `acacia-project`, `acacia-scripting-build`, `acacia-script-cs`,
  `acacia-script-manifest`, `acacia-scripting-tools`, `acacia-runtime`,
  `acacia-render`, `acacia-window`, `acacia-file-lock`; `acacia-gpu` only
  for its default `submit-validation`; optional `acacia-editor-test-support`.
- Dependents: `acacia-editor-app`, `acacia-editor-cli` and the package
  editor crates.

## Features

- The manifest provides input settings and packed node reference decoding.
- `test-support`: live package editor fixtures.
- `route-samples`: route fixtures. `benchmarks`: session latency and shutdown.
- `profiler-tracy`, `profiler-tracy-gpu`, `import-worker-fixtures`.

## Testing

- `src/tests/`: session thread, route snapshots, control, builds,
  declaration reload, managed editor (`acacia-paths`), render ticks,
  capture, import watcher, play gates, presentation, profiler metrics,
  world views, gizmos, light handle, overlays, settings, Rust extensions.
- `tests/integration/editor_ui_play_imports.rs`: UI reload into Play.
- Steps: `breadth.acacia-editor-host`, `fast.editor-host-tests`,
  `editor.declaration-reload`, `isolation.editor-host-cli-lint`,
  `isolation.editor-host-ui-lint`, `formal.reachability.benchmark-workloads`.

## Entry points

- `SessionThread::spawn_services` with `EditorServices`: `prepare_editor`
  and `EditorServices::new` in the windowed editor, `EditorServices::headless`
  (subscribed to `logs::console_tracing_layer`) in the headless host.
- `SessionThread::spawn` for a bare session (internal session, replay).
- `control::spawn` for the live control socket.
