# acacia-ui-core

The UI document model stored in `acacia_node::NodeAsset` files, the authored
DOM tree, external stylesheets, vector images, and the engine's own authoring
surface.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Owns `UINodeDocument` and its codec over `acacia_node::NodeFile` general
  nodes (`acacia.ui.Document`, `acacia.ui.Element`, `acacia.ui.Text`, and
  `acacia.ui.Template` components): authored topology, document-root inline
  stylesheet entries and links, element identities, bindings, collections,
  tables, `<acacia-component>` node-instance provenance, and package
  requirements. No computed style, layout, or runtime state lives here.
- Validates decoded node documents; never parses HTML markup (that belongs
  to `acacia-ui-compiler`).
- Loads `.css` stylesheets (`CascadingStyleSheets`) and `.svg` vector images
  (`UIVectorImage`) through asset loaders.
- Provides `DomTree`, the lightweight authored tree used for collection
  template prototypes and selector tests.
- Publishes the core authoring fragment: the elements, attributes, and
  binding slots every project can write without a package.

## Layout

| Module | Responsibility |
|---|---|
| `src/node_document.rs`, `src/node_document/codec.rs`, `src/node_document/validate.rs` | `UINodeDocument`, `UINode`, `UIElementNode`, `UIStyleEntry`, `UINodeInstanceRef`, `NodeFile` encoding/decoding and validation |
| `src/node_document/binding.rs`, `src/node_document/collection.rs`, `src/node_document/text.rs`, `src/node_document/error.rs` | `UIBindingKind`, `UIBindingTarget`, `UIBindingSurface`, item templates, collection views, tables, `writable_text_slot`, `UINodeDocumentError` |
| `src/dom.rs`, `src/dom/` | `DomTree`, `DomNode`, selector queries |
| `src/css_loader.rs`, `src/engine.rs` | `CssLoader`, `CascadingStyleSheets`, engine-internal `stylesheet` and `cascading_style_sheets` helpers |
| `src/vector.rs` | `UIVectorImage`, `UIVectorShape`, `UIVectorImageLoader` |
| `src/authoring.rs` | `core_authoring_fragment`, `BIND_STYLE_ATTRIBUTE`, element roles |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `UINodeDocument`: a validated UI document decoded from a `NodeAsset`.
- `UIStyleEntry`: one inline `<style>` block or linked stylesheet href in
  tree order on the document root.
- `UINodeInstanceRef`: node-instance provenance (`instance_root`,
  `source_path`, `source_node`, `is_root`) carried by nodes expanded from
  `<acacia-component>`.
- `DomTree` / `DomNode`: template prototype tree with parsed inline style.
- `CascadingStyleSheets`: a parsed linked `.css` stylesheet asset (its
  internal `Stylesheet` is accessed through `engine::stylesheet` and built
  via `engine::cascading_style_sheets`).
- `UIVectorImage`: an SVG drawing as closed outlines, each with one colour
  and one fill rule.

## Invariants and decisions

1. Every UI document is a standard `NodeFile` at `NODE_FILE_FORMAT` (`0`)
   whose nodes carry `dimension = "general"`; `UINodeDocument::from_node_file`
   proves every UUID, parent edge, binding target, collection view, table,
   instance chain, and package requirement resolves before returning.
2. Inline `<style>` blocks and element `style` attributes are stored as
   validated, URL-rebased CSS text rather than raw Rust declaration bytes,
   keeping cached `NodeAsset` payloads decoupled from internal style enums.
3. Inline `<style>` entries and `<link rel="stylesheet">` entries keep tree
   order on `acacia.ui.Document`, so runtime style resolution interleaves
   loaded `CascadingStyleSheets` assets at each link's position with
   anonymous `@layer` identifiers remapped across blocks.
4. Two copies of one `<acacia-component>` element carry distinct
   `instance_root` UUIDs and `acacia_node::remap_descendant_id`-derived
   descendant UUIDs, never relying on child array positions.
5. Packing UI `NodeAsset` bytes (`to_node_bytes`) and encoding vector images
   exist only under `authoring`.
6. The crate links no render, GPU, window, or input crate and not
   `acacia-ui-paint`.
7. The CSS loader drops what it cannot honor and logs each `CssDiagnostic`
   against the asset.

## Dependencies

- `acacia-node` (`default-features = false`, `std`), `acacia-ui-style`,
  `acacia-ui-api`, `acacia-binary`, `acacia-loader`, `acacia-api-desc`,
  `acacia-core`, `acacia-text`, `serde`, `thiserror`, `tracing`, `uuid`.
- Dependents: `acacia-ui`, `acacia-ui-compiler`, `acacia-ui-mount`,
  `acacia-ui-draw`, `acacia-ui-input`, `acacia-ui-import`, `acacia-ui-ffi`,
  `acacia-ui-editor`, `acacia-runtime`, `acacia-build`, `acacia-import`,
  `acacia-editor-app`, `acacia-tween`, `acacia-vfx`, `acacia-dev-docs`.

## Features

- `authoring`: enables `acacia-binary/authoring` and `acacia-node/authoring`
  for packing `UINodeDocument` into binary `NodeAsset` bytes and encoding
  `UIVectorImage`. Turned on by `acacia-ui-compiler`, `acacia-ui-import`,
  and test-only dependencies.

## Testing

- `src/tests/node_document/`: `NodeFile` and packed binary round-trips,
  component node-instance UUIDs, templates and tables, and validation errors.
- `src/tests/dom/`, `src/tests/authoring/`, `src/tests/css_loader/`,
  `src/tests/vector/`.
- Step: `breadth.acacia-ui-core`.

## Entry points

- `CssLoader` and `UIVectorImageLoader`, registered in
  `crates/acacia-ui/src/plugin.rs`.
- `UINodeDocument::{from_node_file, from_node_asset, from_node_bytes,
  to_node_file, to_node_asset}` and `is_ui_node_file`.
- `core_authoring_fragment`, merged by `assemble_authoring_manifest` in
  `acacia-ui-compiler`.
- `script`: opt-in script surface re-exporting `CascadingStyleSheets`.
