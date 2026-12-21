# acacia-ui-import

The UI package's importers: `.html` documents compiled into standard
`NodeAsset`s carrying UI document and element components, `.svg`
drawings flattened into `UIVectorImage`s, and the copy-importer
extension for stylesheets.

Package: `acacia-ui`. Zone: tooling.

## Responsibilities

- Turns authored UI sources into the bytes the runtime loads, so the
  runtime never parses HTML or SVG and a document that fails to compile
  never reaches a screen.
- Owns no compiler or CSS parser: it drives `acacia-ui-compiler`,
  `acacia-node`, and `acacia-ui-core`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` (both importers) and `register_copy_importer_extensions` (`css`; `svg` excluded from the copy importer) |
| `ui_document_importer` | `UIDocumentImporter` (`ui-document`, `html`): loads the composition, compiles it against `ui_authoring_manifest`, writes `acacia.node.nodeasset` |
| `vector_image_importer` | `VectorImageImporter` (`vector-image`, `svg`): `usvg` tree to solid-filled outlines |

## Key types

- `UIDocumentImporter`: `analyze` declares every linked component file
  as a source input, so editing a component reimports the documents
  that use it; `execute` renames each composed file to its project key
  and encodes the compiled `NodeAsset` with `acacia_node::binary::write`.
- `VectorImageImporter`: walks the `usvg` tree, folds group opacity
  into each shape, strokes and dashes outlines before transforming them,
  and keeps only solid-colour fills.

## Invariants and decisions

1. The document importer writes standard `acacia.node.nodeasset` binary
   payloads at `NODE_FILE_FORMAT` (`0`).
2. A compiled document names its composed files by project key
   (`project://assets/...`), so the bytes are identical from every
   checkout. A composed file outside the asset root fails the import.
3. Compile errors fail the import with the compiler's messages, which
   point at the authored line; nothing is written.
4. An SVG import reads one file: `<image>` references are never
   resolved. Gradients, patterns, images, text, clip paths, masks, and
   filters are left out and named in one warning; the import still
   succeeds.
5. Stylesheets must be UTF-8 before the copy importer stores them under
   their runtime type.

## Dependencies

- `acacia-asset` and `acacia-import-core` (importer traits, typed
  payload writing, copy-importer extensions), `acacia-node` (binary
  `NodeAsset` encoding), `acacia-ui-compiler` and `acacia-ui-authoring`
  (compile and manifest), `acacia-ui-core` (vector image, stylesheet,
  UI node document types), `usvg`.
- Dependent: `acacia-import`, through its `acacia-ui` feature.

## Testing

- `src/tests/` holds one module per importer and one for the copy
  extensions. `every_application_ui_document_imports_on_its_own`
  imports each `.html` under `crates/acacia-editor-app/assets/ui` and
  `crates/acacia-launcher-app/assets/ui` on its own.
- Step: `breadth.acacia-ui-import`.

## Entry points

- `register` and `register_copy_importer_extensions`, called by
  `acacia-import`'s import worker when a project enables the UI package.
