# acacia-editor-build

Build-script support for package editor crates: it compiles a crate's
editor UI documents and copies its icons into `OUT_DIR`, where
`acacia_editor_rs::package_asset!` embeds them.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Prepares the `.html` documents and `.png` images under an asset folder
  as the assets of one engine package, loaded in the editor as
  `package://<package>/<path>`.
- Runs only in build scripts; holds no runtime code.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `compile_package_editor_assets`, `prepare_assets`, asset collection, stylesheet inlining and the shared package base styles |

## Key types

- `compile_package_editor_assets`: the build-script call. It prepares
  the assets into `package-editor-assets` under `OUT_DIR` and sets
  `ACACIA_EDITOR_PACKAGE`, which `package_asset!` in `acacia-editor-rs`
  requires.
- `prepare_assets`: the testable core, from an asset root to an output
  folder, reporting failures via `PrepareAssetsError`.

## Invariants and decisions

1. Each document is compiled with `acacia_ui_compiler::compile_ui_document`
   against the engine authoring manifest, so a broken document fails the
   build of the editor crate that ships it.
2. Each `<link rel="stylesheet">` is replaced by an inline `<style>`: an
   embedded document has no asset store to load a linked one from. A link
   must be a relative path inside the asset folder or a
   `package://acacia-graph/` link resolved from
   `crates/acacia-graph-editor/editor-assets/` (emitting
   `cargo:rerun-if-changed`).
3. The package id is lowercase letters, digits and hyphens.
4. Every document gets `PACKAGE_BASE_CSS` from `acacia-editor-theme` as
   the first `<style>` in its head, adding a head when it has none, so
   package panels share the editor's tokens and control defaults while
   the document's own rules follow them in cascade order.

## Dependencies

- `acacia-ui-compiler`, `acacia-node`, `acacia-editor-theme`
  (`PACKAGE_BASE_CSS`), `thiserror`.
- Build-dependency of the package editor crates that embed assets
  (`acacia-ui-editor`, `acacia-animation3d-editor`,
  `acacia-behavior-editor`, `acacia-terrain2d-editor`,
  `acacia-tilemap3d-editor`, `acacia-zone-editor`, the audio editors) and
  of `acacia-package-editor-fixture`.

## Testing

- `src/tests/mod.rs`: documents compile and icons copy under their
  package path, linked stylesheets inline, the base styles come before
  a document's own and reach its rules, and stylesheets outside the
  folder and bad package ids are refused.
- Step: `breadth.acacia-editor-build`.

## Entry points

- `compile_package_editor_assets`, called from a `build.rs`.
