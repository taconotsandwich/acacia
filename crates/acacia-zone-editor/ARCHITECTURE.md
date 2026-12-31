# acacia-zone-editor

Editor tooling for zones: the `ZoneProfile` asset editor with schema
discovery across engine, native and managed sources, name scopes for
name-reference fields, named layer masks, 2D and 3D shape gizmos with
drag handles, and the query debugger with its Play inspection provider.

Package: `acacia-core`. Zone: tooling.

## Responsibilities

- Owns `ZoneSchemaCatalog`, the override schemas a project's profiles
  can use, and `ZoneProfileDocument`, the lossless TOML editing model of
  a `.acaciadata` zone profile.
- Owns the profile's Inspector and Asset Browser surface (`ASSET_KIND`,
  `NEW_ASSET`, `INSPECTOR_ACTIONS`) with `create_zone_profile_asset` and
  `clone_zone_profile_asset`, and the "Zone Profile" window.
- Owns `ZoneNameScopeProvider`, through which package editors supply
  the targets of `NameReference` fields, and `ZoneLayerCatalog`, the 32
  named layer slots of the project settings.
- Owns gizmo geometry and drag handles, and the `ZoneTool2D` and
  `ZoneTool3D` scene tools that draw them and commit drags.
- Owns `ZoneQueryDebugReport`, `ZoneInspectionProvider`, which serves it
  from a Play world, and the "Zone Query Debugger" window.
- Holds no zone runtime logic: snapshots, queries, resolution and the
  profile codec belong to `acacia-zone`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `PACKAGE`, `PLUGIN_NAME`, `register` |
| `profile` (`host`) | Catalog in `src/profile/schema.rs`; document and clones in `src/profile/document.rs`; field parsing and validation (`ZoneFieldValueError`) in `src/profile/values.rs`; providers and asset creation in `src/profile/inspector.rs`; `ZoneProfileWindow` in `src/profile/window.rs` (`shell`) |
| `name_scope` (`host`) | `ZoneNameScopeProvider`, `ZoneNameChoice`, `ZoneNameDiagnostic`, `resolve_choices`, `diagnose_target` |
| `layers` (`host`) | `ZoneLayerCatalog`, `ZoneLayerParseError`, `format_mask`, `parse_mask` |
| `gizmos` (`host`) | Boundary and falloff primitives in `src/gizmos/geometry.rs`; declarative `ToolHandle` builders and world-point drag evaluators in `src/gizmos/handles.rs`; marching squares and hull edges in `src/gizmos/hull.rs` |
| `tools` (`shell`) | `ZoneTool2D`, `ZoneTool3D` |
| `debugger` (`host` or `runtime`) | Report (`ZoneDebugQueryError`) and anchor discovery in `src/debugger/report.rs`; the authored-state evaluator in `src/debugger/session.rs` (`host`); `ZoneQueryDebuggerWindow` (`ZoneDebuggerWindowError`) in `src/debugger/window.rs` (`shell`) |
| `runtime` (`runtime`) | `ZoneInspectionProvider` |
| `build.rs`, `editor-assets/zone/` | Under `shell`, compiles the window documents and gizmo icon as `acacia-core` editor assets |

## Key types

- `ZoneSchemaCatalog`: an authoring `ZoneOverrideRegistry` plus one
  `DiscoveredZoneSchema` per type name, each with its owner and
  `ZoneSchemaOrigin` (`Builtin`, `NativeProject`, `ManagedProject`), and
  the diagnostics of discovery.
- `ZoneProfileDocument`: a `toml_edit` document with one
  `ProfileBlockView` per override block, known or not, and edit methods
  (`add_override_block`, `remove_override_block`, `set_field_override`,
  `set_field_value`).
- `ZoneQueryDebugReport`: one capture at a point and layer mask: its
  `ZoneDebugSourceKind`, snapshot revisions and counts, the anchors, and
  per override type the base and resolved fields with each source zone's
  contribution, layer match and type eligibility.

## Flow

Editor hosts call `register` with their `EditorRegistry`. Under `host` it
adds the profile asset kind, "zone_profile" Asset Browser entry and clone
action. Under `runtime` it exports `ZoneInspectionProvider` for
`acacia-play-child`'s `with_inspection_provider`. Shell windows and tools
declare into `EDITOR_DECLARATIONS` via `editor_window`/`editor_tool`. An
Inspector edit (`zone.add_override`, `zone.remove_override`, `zone.override:`
or `zone.value:`) discovers the catalog, parses and edits the document, and
writes `to_toml` as one labelled rewrite that reverts if import fails. The
debugger window sends `ZoneDebugQueryRequest` (point, layers, anchor, type
filter) to `acacia.zone` on the Play inspection session;
`ZoneInspectionProvider` answers with `build_zone_debug_report` JSON.
Without Play, `evaluate_session_state` and `evaluate_snapshot` build the
same report from authored nodes (with their `Falloff` curves) and on-disk
profiles in a scratch `World`; each row's factor is `RawZoneRow::factor`,
the falloff a query applies.

## Invariants and decisions

1. `ZoneSchemaCatalog::discover` takes built-in schemas from
   `collect_zone_schemas`, limited to the project's enabled package
   crates, native ones from the project's play image, and managed ones
   from emitted `zone_schema_manifest.json` files, owned by
   "managed:gameplay". A native schema equal to a built-in one is
   skipped, a managed one never takes a type name already found, and a
   schema that fails to register is a diagnostic, not an error.
2. The catalog registry is authoring, so a profile with types the
   catalog lacks still opens. The document validates known blocks and
   keeps unknown blocks and untouched TOML as written.
3. Creating or cloning a profile refuses an existing path, writes the
   file atomically, imports it, deletes the file if the import fails,
   and is one undo step. Cloning validates and round-trips the source.
4. `ZoneTool2D` and `ZoneTool3D` declare `ToolHandle`s in `on_draw` and
   commit live via `EDITOR_SESSION_INSPECTOR_SET_VALUE` in `on_handle`,
   so the host drives picking, snapping, single-step undo and cancel.
5. `discover_world_anchors` finds anchors by a field with the
   `ZoneLayers` attribute (and an optional `ZoneAnchor` field), skipping
   `Zone2D` and `Zone3D`, so camera and listener anchors need no render
   or audio dependency.
6. Name scopes live only in the editor registry; `acacia-zone` and its
   script surfaces carry no scope state. A layer catalog without its
   settings file falls back to the default `ZoneLayerSettings`.
7. No `unsafe` code (`forbid(unsafe_code)`).
8. Zone gizmos draw in the editor theme's `ViewportPalette`: boundary and
   falloff band (at `ZONE_FALLOFF_ALPHA`) in the accent, hard edge in the
   text color, and declarative handles (`ZONE_HANDLE_SIZE_PX` square in
   2D, axis sliders or squares in 3D) styled by the viewport theme.

## Dependencies

- Always `acacia-editor-protocol`. With `host`: `acacia-editor`,
  `acacia-editor-theme`, `acacia-project`, `acacia-import`,
  `acacia-scripting-core`, `acacia-zone`, `acacia-node`, `toml_edit` and
  others; with `shell`, `acacia-editor-rs`, `acacia-script-rs`,
  `acacia-ui-api` and `acacia-editor-build`; with `runtime`, the zone, node
  and inspection crates.
- `dependency_contract` (`zone_editor_excludes_render_gizmos_and_audio`)
  refuses any declared dependency whose name starts with `acacia-audio`,
  `acacia-environment`, `acacia-gizmos`, `acacia-material`,
  `acacia-post` or `acacia-render`.
- Dependents: `acacia-editor-app`, `acacia-editor-cli`, `acacia-play-child`
  (`runtime` alone) and four audio editors;
  `acacia-audio-monitor-editor` opens the debugger through `open_for_query`.

## Features

- No default features; `register` then adds nothing.
- `host`: the profile, name scope, layer, gizmo and session debugger
  modules; turns on `authoring` in `acacia-zone`, `acacia-node`,
  `acacia-asset`, `acacia-binary` and `acacia-app`.
- `shell`: `host` plus the windows, the tools and the editor assets.
- `runtime`: the report and `ZoneInspectionProvider`; turns on
  `authoring` in `acacia-node` but not in `acacia-zone`.

## Testing

- `tests/integration/main.rs` (needs `host`): gizmos and handles,
  linkage (package, plugin name and registry claims), name scopes and
  layers, profile authoring and creation, the query debugger;
  `runtime_integration` and `shell_integration` with their features.
- `breadth.acacia-zone-editor` runs the tests with `host`, `shell` and
  `runtime` and the `import.fixture-worker` fixture.
- The feature-coverage rows check each feature on Linux and macOS,
  denying warnings on Linux; `_lint-editor` in `.config/just/lint.just`
  lints it with all three features.

## Entry points

- `register` from the editor hosts' package editor lists.
- `ZoneSchemaCatalog::discover`, `ZoneProfileDocument::parse`,
  `create_zone_profile_asset`, `clone_zone_profile_asset`.
- `ZoneQueryDebuggerWindow::open_for_query`, `build_zone_debug_report`,
  `evaluate_session_state`.
