# acacia-script-rs-derive

The author-facing proc macros for Rust plugins: `#[script]`, `#[data]`, the
value-tree codec, the behavior leaves and task types, inspector attributes and
the editor declarations.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Turns annotated items into records and declarations `acacia-script-rs`
  collects, with no runtime types of its own: generated paths go through the
  script API's `__private` module, so a game depends on the `acacia` facade
  alone. The editor attributes are for the engine's editor crates, which
  name `acacia-editor-rs` and `acacia-script-rs` themselves.
- Rejects bad arguments at expansion as `syn::Error` compile errors.

## Layout

| Module | Responsibility |
|---|---|
| `parse` (`data_args`, `field_args`, `presentation`) | `#[script]` and `#[data]` arguments, the struct and its `#[field]` markers |
| `emit` (`fields`, `record`) | The record builder: field deserialization, metadata and defaults; callback probes, access lists, layout claims |
| `serializable`, `options`, `project_settings`, `script_methods`, `inspector_attribute` | The value-tree codec by the managed generator's rules; `#[options]` schema registration; `#[project_settings("key")]` `ProjectSettingsType` binding and `PROJECT_SETTINGS_CLAIMS` registration; timeline method-call dispatch; the twin of a C# `InspectorAttribute` |
| `behavior` | `behavior_leaves`: the `LeafProvider` of an impl block whose fns carry `#[condition]`, `#[task]` or `#[action]`; `behavior_task_type`: a task struct's `BehaviorTaskType` from its `#[field]`s |
| `editor`, `editor_types`, `editor_panels`, `editor_windows`, `editor_window_state` | The code hooks (optional `CodeLoadReason` / `CodeUnloadReason` parameter) and play-mode hooks, `menu_item`, `shortcut`, `draw_gizmo`; `overlay`, `settings_page`, `editor_window` and its window field capture |
| `editor_inspectors`, `editor_runtime` | `component_editor`, `custom_field_drawer`, `field_drawer`; `editor_tool`, `graph_schema`, `graph_live_adapter`, `graph_node_preview_provider`, `asset_preview_provider`, `build_processor`, `asset_postprocessor` (emitting `order` on both declaration and callback) |
| `route`, `syn_ext` | `route` and the `RouteSchema` derive; shared parsing helpers |
| `paths` | `SCRIPT_API`: `<facade>::__private::script` in a crate that names the `acacia` facade, `::acacia_script_rs::__private` in any other, through `acacia-macro-paths`; `EDITOR_API`: `::acacia_editor_rs::__private` in every crate |

## Key types

- `ScriptInput`, `DataInput`, `FieldSpec`: what `parse` hands to `emit`.

## Invariants and decisions

1. Names are derived, never authored: `<crate>::<TypeIdent>` from `CARGO_CRATE_NAME`.
2. A record is a runtime builder fn in `SCRIPT_RECORD_BUILDERS` or
   `DATA_RECORD_BUILDERS`, since autoref-specialization probes cannot run in
   `const` evaluation; mask bits and thunk slots come from the same probes.
3. `#[data]` takes only an optional dotted `name`, naming its `TreeObject`
   codec; `Asset::TYPE_NAME` is that codec's `SIMPLE_NAME`.
   A stored field name is the snake_case form of the field's name, and a
   script, struct or unit enum is named `<crate>::<Ident>` unless it names
   itself; `#[formerly_named("..")]` on the type, field or enum member
   lists the names it had.
4. Editor attributes append to `EDITOR_DECLARATIONS` and `EDITOR_CALLBACKS`;
   function pointers stay in the binary that links the crate, and the editor
   reads the declarations as JSON.
5. Every emitted path starts at `paths::SCRIPT_API` or, for what
   `acacia-editor-rs` defines (its factory slices, their `linkme`, the
   window, tool, inspector and processor traits and helpers),
   `paths::EDITOR_API`;
   never at an engine crate by name. `EDITOR_API` is always the direct
   path, as the facade has no editor API. The other roots come
   from `acacia_macro_paths::private_root`: the facade path, under the name
   the crate gives `acacia`, when it is the facade or names it in a
   `[dependencies]` table, since a game names only the facade; the direct
   path otherwise (engine crates, their tests and `trybuild` projects, tools).
6. `access(..)` call types (`call_read`, `call_write`) expand to their
   `CallAccess` claims, folded into the written lists by an
   `AccessDeclaration` in `const` evaluation: the record holds names and
   claims alone, the same shape as for names written out, so the host
   resolves both one way. `call_read` takes a type's `READ`, `call_write`
   its `READ` and `WRITE`; a type that is not a call type fails at the
   attribute.
7. Arguments are checked by `acacia_script_manifest::editor`, by
   `is_absolute_http_url` and `EditorIcons::name` from `acacia-api-desc`,
   and route names by `acacia_scripting_tools::validate_script_route_name`.

## Dependencies

- `acacia-api-desc`, `acacia-macro-paths`, `acacia-script-manifest`,
  `acacia-scripting-tools`, `syn`, `quote`, `proc-macro2`.
- Dependents: `acacia-script-rs` re-exports the script macros,
  `acacia-behavior` the behavior ones and `acacia-editor-rs` the editor
  attributes; depending on any of them would be a cycle.

## Testing

- `src/tests/`, wired by `#[path]` from the module each tests. Steps:
  `breadth.acacia-script-rs-derive`; `quality.scripting-diagnostics` runs the
  `trybuild` fixtures in `crates/acacia-script-rs/tests/fixtures/scripting/`,
  and `fast.editor-rs-tests` those of the editor attributes in
  `crates/acacia-editor-rs/tests/fixtures/`.

## Entry points

- The macros in `src/lib.rs`, the hooks among them made by `editor_hook`;
  `acacia-script-rs` re-exports the script macros, `acacia-behavior` the
  behavior ones and `acacia-editor-rs` the editor attributes.
