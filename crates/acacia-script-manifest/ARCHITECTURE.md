# acacia-script-manifest

The documents a script-bearing image publishes about itself: the
canonical JSON manifest of its `#[script]` and `#[data]` types, and the
editor startup declaration document both editor-code producers emit.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns the document shapes, the field-kind vocabulary (`FieldKind`,
  `FieldContainer`) and the schema number a reader checks
  (`SCRIPT_MANIFEST_JSON_SCHEMA`) to accept a published image manifest.
  Deserialization also checks `SCRIPT_ABI_REVISION` for native script
  image metadata.
- Owns `ManagedEditorDeclarations`, its single decode and validation
  path (`parse_declarations`, `validate_declarations`) and how documents
  from several producers compose (`ManagedEditorDeclarations::append`).
- Depends on serde alone, plus `acacia-scripting-tools` for route names
  with `json`, so a reader such as the editor learns which scripts a
  project has without linking the script runtime or its ABI. Building
  the manifest from an image's registries lives in `acacia-script-host`.
- No `unsafe` code (`#![forbid(unsafe_code)]`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `ScriptManifestJson`, `ScriptJson`, `DataJson`, `FieldJson`, `FieldAttributeJson`, `LayoutClaimJson`, `ZoneSchemaJson`; `FieldKind`, `FieldContainer`; `to_canonical_json` |
| `editor` | `ManagedEditorDeclarations` and one declaration type per editor extension (routes, windows, commands, menu items, shortcuts, tools, gizmos, hooks, build processors and asset postprocessors with `order`, settings pages, component editors, field drawers, graph schemas, graph live adapters, graph node preview providers, ...); value checks such as `menu_item_path_error`, `editor_id_error` and `asset_extension_error`; `DeclarationError` |
| `src/editor/asset_paths.rs`, `src/editor/shortcut.rs`, `src/editor/levels.rs`, `src/editor/identities.rs` | `package://` asset paths and tool icons; `ShortcutChord` parsing; `DeclarationLevel` choice; duplicate-name detection across producers |

## Key types

- `ScriptManifestJson`: one image's manifest: schema, plugin ABI
  revision, scripts, data types and native zone override schemas.
- `ScriptJson`: a script's name, type id, callback mask, execution order,
  size and alignment, declared component, resource and event access,
  fields, layout claims, presentation, requirements and former names.
- `ManagedEditorDeclarations`: every editor extension one producer
  declares. The managed editor hands it as JSON; the Rust producer
  serializes the same type, so both share one set of field names.
- `DeclarationLevel`: `Engine`, `Package` or `Project`. For one target a
  project's component editor or field drawer replaces a package's, which
  replaces the engine's; two at the winning level conflict.

## Invariants and decisions

1. `to_canonical_json` renders through `serde_json::Value`, whose maps
   are ordered, so equal manifests have equal canonical text. The play
   child writes exactly that text, so a consumer compares files byte for
   byte.
2. `FieldJson::kind` is text, not `FieldKind`: a kind this build does not
   know stays readable, and `FieldKind::from_name` answers `None` for it
   instead of failing the whole document.
3. `FieldKind` and `FieldContainer` discriminants are pinned and dense;
   tests hold the order.
4. `append` validates both documents before it changes anything; a name
   declared by two producers is a `DuplicateIdentity` error naming both.
5. The editor document rejects unknown fields (`deny_unknown_fields`).
6. A component editor or field drawer declaration says whether it edits
   several selected nodes at once (`supportsMultiEdit`); a document that
   leaves it out declares no multi-edit support.

## Dependencies

- `serde`; with `json` also `serde_json`, `thiserror` and
  `acacia-scripting-tools`.
- Dependents: `acacia-script-host` and `acacia-script-rs-derive` (render
  and declare), `acacia-play-child` (writes the manifest),
  `acacia-editor-manifest` (reads it), `acacia-editor`,
  `acacia-editor-host`, `acacia-editor-rs`, `acacia-build`,
  `acacia-project`, `acacia-runtime` and `acacia-zone-editor`.

## Features

- `json` (default): the documents, their constructors and the editor
  declarations. Without it the crate keeps `FieldKind`,
  `FieldContainer`, the `package://` path helpers (`package_asset_path`,
  `tool_icon_error`) and the `EDITOR_DOCK_AREAS`, `EDITOR_DIMENSIONS`,
  `EDITOR_PLACEMENTS` and `EDITOR_BUILTIN_TOOL_IDS` lists (with
  `node_creation_placement_error` and `is_builtin_tool_id`), for builds
  without `serde_json`; `acacia-script-host` turns it on with its `std`
  feature.
- `std`: the `std` feature of `serde`; implied by `json`.

## Testing

- `src/tests/lib.rs` (canonical text, kind names, pinned
  discriminants), `src/tests/editor_collisions.rs` (duplicate names and
  levels across producers), `src/tests/editor_shortcuts.rs`.
- Steps: `breadth.acacia-script-manifest`.

## Entry points

- `ScriptManifestJson::to_canonical_json`, called by
  `emit_script_manifests` in `crates/acacia-play-child/src/emit.rs`.
- `parse_declarations`, the decode path of every editor-code producer
  (`crates/acacia-editor-host/src/managed_editor/bootstrap.rs`).
