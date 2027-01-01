# acacia-editor-protocol

The editor's wire contract: the request and response envelope, the route
registry every host, client, package editor and generated binding names
routes from, the agentic tool arguments, and the shared value types of
assets, builds, events, field paths, startup and viewport tools.

Package: none. Zone: tooling.

## Responsibilities

- Defines `EditorHostRequest`, `EditorHostResponse`, `EditorHostValue`,
  `EditorHostError` and `EditorHostErrorKind` (`ALL`, `wire_name`, `csharp_name`).
- Declares every route once as a `RouteSpec`: constant, api name, kind, scope,
  agent and off-thread marks, requirements, arguments, result, refresh targets
  and `Route`. `compiled_with` names the engine packages a route is compiled
  with; `route_gates` pairs them with route ids.
- Merges the `EditorRegistry`'s route groups into `ROUTE_GROUPS` in a fixed order.
- Defines the three agentic tools, their arguments and limits, and the part of
  an `Acacia.Editor.Session.Status` answer that names the session.
- Owns the job model, the bounds of a result, the board that shows a session's
  jobs and their events, and the on-disk job store (`jobs`), whose records
  outlive the session that wrote them.
- Holds the one lock an editor takes on its project and the record that names
  the editor (`editor_lock`): `editor.lock` and `editor.json` in `.acacia/editor/`.
- Holds the data types both sides of the editor share: asset changes, previews,
  builds, events, field paths, viewport tool shapes, declarative handles
  (`ToolHandle`, `ToolHandleEvent`, `ToolDrawOutput`), gizmo shapes
  (`GizmoMarkerShape`, `GizmoDepthMode`), and `GizmoIconComponent` (`GizmoKind` scene view icons).
- Defines how an editor reports its start to the launcher (`startup`): the steps
  and events, the editor's `StartupReport`, and the snapshot files it writes and
  the launcher reads in the directory `ACACIA_EDITOR_STARTUP_DIR` names.
- Defines the single-instance launcher lock and socket name (`launcher`)
  over `launcher.lock` and `launcher.sock`, and `focus`. Serves the route
  socket transport on Unix (`control`: `spawn`, `call`) for any handler; it
  waits in accept and reads with no timer, and tries a failed accept again.

## Layout

| Module | Responsibility |
|---|---|
| crate root | Envelope types, `JoinedFailuresError`, `join_failures`, `EditorRegistry`, `LinkedPackageEditor`, `install_editor_registry`, `ensure_editor_registry_with`, `editor_registry` |
| `routes` | `RouteSpec`, `RouteKind`, `Route`, `RouteRequirement`, `RefreshTarget`, `RouteArgumentError`, `route_specs`, `route_spec`, `route_ids`, `route_gates`, `registry_fingerprint`, argument validation |
| `src/routes/registry/` | One file per route area with its `ROUTES` and `api` constants; `managed_editor.rs` holds editor extension routes (commands served across all providers and C#-served routes); `ROUTE_GROUPS` |
| `src/routes/live.rs`, `src/routes/undoable.rs`, `src/routes/similar.rs`, `src/routes/route_type.rs` | Live route arguments, `UndoableRoutes`, `similar_routes`, `RouteType` |
| `agentic` | `editor_tool_definitions`, `ListArguments`, `RunArguments`, `ObserveArguments`, `SessionRegistration`; `src/agentic/catalog.rs` turns a `RouteSpec` into a tool descriptor; `src/agentic/answer.rs` is what every process that answers a `run` shares: what its caller reaches (`Access`), the check of a call's arguments and the shape of a refusal |
| `jobs` | `Job`, `JobId`, `JobStatus`, `JobStore`: a session's job records and result artifacts under `.acacia/editor/jobs/<session>/`, which `JobStore::of_worker` writes for a session another process holds; `new_session_id`, `run_label`, `duration_ms`; `jobs::board` holds `JobBoard`, the jobs of one session as `observe` shows them, with their records and how many a session keeps; `jobs::events` its `EventLog`; `jobs::output` cuts a message or a result to its byte limit and spills the whole result to an artifact, `StepResults` for the steps of one run |
| `callback` | Two-phase byte exchange helpers for managed editor callbacks |
| `editor_lock` | `EditorLock`, `EditorPresence`, `EditorRecord`, `EditorEndpoint`, `HostMode`, `find_editor`, `ensure_closed`, `EditorLockError` |
| `assets`, `build`, `events`, `field_path`, `viewport` | Shared value types; `events` holds `EditorEventKind` wire names and subscription bitmasks (`bit`, `ALL_MASK`); `build` holds the profiles (`BuildProfileId::new` names target, configuration and role, `build_profile_parts` reads them back), `DirectBuildRequest`, `PlayerBuildCall`, the `LightingBakeReport` and the `BuildReport` with its output and executable paths |
| `launcher` | `LAUNCHER_LOCK_FILE`, `LAUNCHER_SOCKET_FILE`, `LauncherLock`, `try_acquire_lock`, `focus` |
| `startup` | `STARTUP_DIR_ENV`, `StartupStep`, `StartupEvent`, `StartupProgress`, `StartupFiles`, `unix_now_ms`; `startup::report` holds `StartupReport`, `startup::snapshot` holds `StartupSnapshot`, `StartupVerdict` and `StepDuration` |

## Key types

- `RouteSpec`: one route's full description. `descriptor` feeds
  `registry_fingerprint`, and `route_descriptor` turns it into an
  agentic tool with input and output schemas.
- `RouteSpec::agent` and `off_thread` (not in `descriptor`): agents reach all
  routes except launcher focus, package publish, undo scopes and
  `UI.SetElementImage`; only built-in tools answer off-thread.
- `Caller`: who a `list` or `run` speaks for: `Client`, the default, or `Agent`,
  which needs a host built with the `acacia-agent` feature.
- `RouteSpec::scope`: the `RouteScope` of `acacia-scripting-tools` a route acts
  on. An editor serves a route only when it serves its scope, which `list`
  gives. `route_group!` names the type through `__private`, so a package editor
  crate declares its routes without depending on that crate.
- `Route`: which route a spec declares, for the code that serves it to
  match. It names no server: each host runs the routes it has a handler for.
  `agentic_route_specs` lists the transport's verbs (`AgenticRoute`).
- `EditorRegistry`: a type-keyed set of lists, installed once per process,
  through which package editor crates contribute `PackageRouteGroup`
  entries and other extensions.
- `LinkedPackageEditor`: a registry entry naming a package editor crate
  compiled into the editor process, by its Rust plugin name.
- `Job`: a run job's `JobId` (`<session uuid>:<sequence>`), `JobStatus`, label,
  progress and message. `JobStore` writes records whole and holds `alive.lock`
  for the session's life; a job it left unfinished reads `Interrupted`. Opening
  a store forgets ended sessions past the 16 newest that are older than a day.
- `JobBoard`: takes its locks in the order jobs, records, events, so a job's
  end is on disk before anyone sees it.
- `EditorPresence`: the lock an editor process holds as it opens,
  replaces and closes its project, and the endpoint its record names.
  `find_editor` answers who holds a project's lock (`OpenEditor`).
- `StartupFiles`: one project's startup directory: `current.json` (the
  latest start) and `last.json` (the last start that reached Ready).
- `StartupReport`: applies each `StartupEvent` of the editor's start to a
  `StartupSnapshot` and writes it; `disabled` reports nothing.

## Invariants and decisions

1. A route is named for its scope (`Acacia.Launcher`, `Acacia.Project`,
   `Acacia.Editor.Session`, `Acacia.Editor.Window`), then
   `<Service>.<Operation>` or the operation, never repeating the scope.
   Wire verbs keep their own names. Each name has one production
   literal, its constant: the name without `Acacia` in upper snake case.
2. `registry_fingerprint` is a 64-bit FNV-1a digest of every descriptor
   in registry order, returned by `list` as `registryFingerprint`
   so a client can tell when the routes it holds differ from the host's.
3. Every route has exactly one scope. Only Session queries and undoable
   Session routes may join an atomic batch, whose rollback is one undo.
4. `run` of a job route ends with the spec's `result`, in an editor as on the
   command line. Code in the editor that calls the route gets the run job's id at
   once, or null for ended work. Every host takes the same arguments.
5. Wire types live only here. Requests, responses, `ToolShape`, `ToolHandle`,
   `ToolDrawOutput` and `GizmoShape` reject unknown fields; validation refuses
   non-finite numbers and duplicate handle ids.
6. The registry is installed once; `ensure_editor_registry_with` builds it.
7. The editor never waits on its launcher. A step or verdict is on disk when
   `record` returns, items at most every 50 ms; a failed write is logged once.
   Each write renames a whole file, and nothing is taken after the first verdict.
8. One editor, windowed or headless, has a project open. It holds the
   project's `editor.lock` exclusively from before it opens the project
   until it closes it, and `EditorLock::acquire` fails for any other,
   naming the holder. The OS frees the lock of a process that dies, so
   the lock alone says whether an editor is open and a record beside a
   free lock counts for nothing. A look (`find_editor`) holds it shared
   for an instant and never waits.
9. The holder writes its record right after it takes the lock, whole
   (written beside itself and renamed), and names its endpoint only while
   its socket answers: after the bind, and until just before it closes.
10. The lock is a file in the project, so every path to it finds the same lock.

## Dependencies

- `acacia-asset` (`RuntimeRole`, for build profile ids and reports),
  `acacia-core`, `acacia-scripting-tools`, `acacia-file-lock` (editor, launcher
  and job store locks), `serde`, `serde_json`, `thiserror`, `tracing`, `uuid`.
- Dependents: every editor crate (`acacia-editor`, `acacia-editor-host`,
  `acacia-editor-client`, `acacia-editor-mcp`, `acacia-editor-cli`,
  `acacia-editor-runtime`, `acacia-editor-rs`, `acacia-play-child`), the
  package editor crates, `acacia-launcher`, `acacia-launcher-ui`,
  `acacia-build`, `acacia-bindgen` and `acacia-cli`.

## Testing

- `src/tests/`: registry, undoable routes, envelope helpers, asset, build, callback, event, field
  path, viewport and agentic session types; the job board and store and the bounds of a result; who
  gets a project's editor lock and what its record says; the control transport and a failed accept;
  the launcher lock and `focus`; the startup files, snapshot updates and durations and their writing.
- `tests/integration/`: wire shapes, value accessors, route names, kinds,
  groups, result types, similar-name hints, the fingerprint, the registry
  contract, and source scans that keep route literals and wire types here.
- Steps: `breadth.acacia-editor-protocol`, `replay.route-registry-contract`, `replay.route-registry-architecture`.

## Entry points

- `route_specs`, `route_spec` and `api` for route lookups; `decode_request`,
  `encode_response` and their pairs for the wire.
- `ensure_editor_registry_with` at process start.
