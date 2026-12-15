# acacia-ui-core

The UI document model a runtime mounts: the validated compiled
document, the authored DOM tree, external stylesheets, vector images and
the engine's own authoring surface.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Holds `CompiledUIDocument`, the immutable half of a mounted UI:
  authored topology, normalized styles, element identities, bindings,
  collections and package requirements. No computed style, layout or
  runtime state lives here.
- Validates compiled parts into a document; never parses markup or CSS
  for one (that is `acacia-ui-compiler`).
- Loads compiled documents (`.html` imports), `.css` stylesheets and
  vector images through asset loaders.
- Provides `DomTree`, the element and text tree the mounting crates
  build from a compiled document.
- Publishes the core authoring fragment: the elements, attributes and
  binding slots every project can write without a package.

## Layout

| Module | Responsibility |
|---|---|
| `src/compiled.rs` | `CompiledUIDocument`, `CompiledUIDocumentParts`, schema version |
| `src/compiled/validate.rs` | the check every document passes before it exists |
| `src/compiled/node.rs`, `src/compiled/strings.rs`, `src/compiled/source.rs` | nodes, the string table, source locations |
| `src/compiled/style.rs` | compiled rules, keyframes, font faces and stylesheet links |
| `src/compiled/binding.rs`, `src/compiled/collection.rs`, `src/compiled/table.rs`, `src/compiled/text.rs` | `CompiledBindingTarget`, bindings, item templates, tables, writable text slots |
| `src/compiled/component.rs`, `src/compiled/package.rs` | component expansions, package requirements |
| `src/compiled/loader.rs`, `src/compiled/error.rs` | `CompiledUIDocumentLoader`, `CompiledUIDocumentError` |
| `src/dom.rs`, `src/dom/` | `DomTree`, `DomNode`, selector queries |
| `src/css_loader.rs` | `CssLoader`, `CascadingStyleSheets` |
| `src/vector.rs` | `UIVectorImage`, `UIVectorShape`, `UIVectorImageLoader` |
| `src/authoring.rs` | `core_authoring_fragment`, `BIND_STYLE_ATTRIBUTE`, element roles |
| `src/script.rs` | Explicit opt-in script API re-exports |
| `compiled/declarations.txt` | `COMPILED_UI_DECLARATIONS`, the stored shape of every declaration |

## Key types

- `CompiledUIDocument`: a document whose every index resolves.
- `CompiledUIDocumentParts`: the wire tables, and the only way to build
  a document.
- `DomTree` / `DomNode`: the authored tree with parsed inline style,
  local ids and capture and bubble listener and stop masks.
  `DomTree` summarizes those masks across its nodes for routing.
- `CascadingStyleSheets`: a parsed linked stylesheet.
- `UIVectorImage`: an SVG drawing as closed outlines, each with one
  colour and one fill rule.

## Invariants and decisions

1. A compiled document exists only after validation proves every
   index resolves, the tree is a tree and every table agrees with the
   nodes it points at.
2. Bytes of another `COMPILED_UI_DOCUMENT_SCHEMA_VERSION` are refused,
   so a stale document is rebuilt rather than read.
3. A declaration is stored under its property identifier, so adding a
   longhand leaves older documents readable. A change to how a
   declaration is stored changes `compiled/declarations.txt`, and the
   `acacia-ui-import` cache key follows its digest.
4. Two copies of one authored element differ by their component
   instance path, never by their position in a child array.
5. Writing compiled documents and vector images is a build act: the
   encoders exist only under `authoring`.
6. The crate links no render, GPU, window or input crate and not
   `acacia-ui-paint`.
7. The CSS loader drops what it cannot honor and logs each
   `CssDiagnostic` against the asset.
8. Inline rules, `@keyframes` and `@font-face` rules are stored in tree
   order, and each `CompiledStylesheetLink` records how many of each
   precede it, so a runtime cascades a linked sheet at its link.
   Validation refuses a link placed before an earlier one or past the
   styles the document holds.
9. Selector specificity is derived from the stored selector components
   when a compiled document is decoded. The conditions after a
   pseudo-element are stored as selector components, so `:is()`, `:not()`
   and `:where()` written there survive the round trip.

## Dependencies

- `acacia-ui-style` (stylesheets, selectors), `acacia-ui-api`
  (authoring types), `acacia-binary`, `acacia-loader`,
  `acacia-api-desc`, `acacia-core`, `serde`, `thiserror`, `tracing`.
- Dependents: `acacia-ui`, `acacia-ui-compiler`, `acacia-ui-mount`,
  `acacia-ui-draw`, `acacia-ui-input`, `acacia-ui-import`,
  `acacia-ui-ffi`, `acacia-ui-editor`; also `acacia-runtime`,
  `acacia-build`, `acacia-import`, `acacia-editor-app`,
  `acacia-graph-view-ui` (also at build time), `acacia-tween`,
  `acacia-vfx` and `acacia-dev-docs`.

## Features

- `authoring`: adds `CompiledUIDocument` and `UIVectorImage` encoding
  (`acacia-binary/authoring`). Turned on by `acacia-ui-compiler`,
  `acacia-ui-import` and `acacia-graph-view-ui`,
  and by test-only dependencies.

## Testing

- `src/tests/compiled/`: validation, tables, selectors, conditions,
  binding targets, and `src/tests/compiled/declaration_shapes.rs`
  comparing the committed `compiled/declarations.txt` with the stored
  shapes.
- `src/tests/dom/`: building a `DomTree`, `content_matches` and element
  content.
- `src/tests/boundary_tests/`: the manifest names no render, GPU,
  window, input or paint crate.
- `src/tests/authoring/`, `src/tests/css_loader/`, `src/tests/vector/`.
- Step: `breadth.acacia-ui-core`.

## Entry points

- `CompiledUIDocumentLoader`, `CssLoader` and `UIVectorImageLoader`,
  registered in `crates/acacia-ui/src/plugin.rs`.
- `core_authoring_fragment`, merged by `assemble_authoring_manifest`
  in `acacia-ui-compiler`.
- `script`: opt-in script surface re-exporting `CascadingStyleSheets` and `CompiledUIDocument`.
