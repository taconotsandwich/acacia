# acacia-ui-compiler

The UI document compiler: parses authored markup, checks it against
the assembled authoring manifest and produces the `CompiledUIDocument`
a runtime mounts.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Holds the engine's only HTML parse (`parse_ui_source`, on
  `html5ever`), producing an authored source tree with line ranges and
  no runtime state.
- Resolves `<link rel="acacia-component">` imports into one source
  document (`load_ui_source`, `resolve_ui_source`).
- Compiles elements, identities, bindings, components, slots, item
  templates, tables, select popups and inline CSS into compiled parts,
  and reports every problem as `UICompileErrors`. Authored event
  attributes compile to listener and stop masks for capture and bubbling.
- Describes a document for the editor (`describe_ui_document`): its
  elements, attributes, bindings, components and packages.
- Assembles the authoring manifest from the engine's fragments and the
  selected packages' fragments.

## Layout

| Module | Responsibility |
|---|---|
| `src/source.rs`, `src/source/` | source tree, html5ever sink, component imports, resource links |
| `src/compile.rs` | `compile_ui_document`, `compile_ui_source`, the document builder |
| `src/compile/elements.rs`, `src/compile/binding.rs` | element identity, text nodes, attributes, property and `acacia-bind-style` bindings |
| `src/compile/component.rs`, `src/compile/expand.rs`, `src/compile/slot.rs` | component definitions, expansion, slot projection |
| `src/compile/template.rs`, `src/compile/table.rs` | item templates and tables |
| `src/compile/select.rs`, `src/compile/panels.rs` | select option and optgroup popups and a select's leading `button`, `acacia-tabs` and `acacia-split-view` checks |
| `src/compile/styles.rs` | inline `<style>` (including `@layer` order and anonymous layer remapping) and stylesheet links in tree order, `style` attributes |
| `src/descriptor.rs` | `UIDocumentDescription`, `UIAttributeRole`, `UIBindingTargetDescription` |
| `src/diagnostic.rs` | `UICompileError`, `UICompileErrorKind`, `UICompileErrors` |
| `src/manifest.rs` | `assemble_authoring_manifest`, `AUTHORING_MANIFEST_PATH` |
| `authoring/manifest.txt` | the committed engine authoring surface |

## Key types

- `UISourceDocument` / `UISourceElement`: what the markup says.
- `UICompileErrors`: every rejection, each with its source location.
- `UIDocumentDescription`: the compiler's answer to what a document
  offers an author.
- `CompiledUIDocument`, re-exported from `acacia-ui-core` so a caller
  of the compiler alone can name its result.

## Flow

1. `parse_ui_source` (or `load_ui_source` with imports) builds the
   source tree. The sink honors HTML insertion locations, including foster
   parenting, and coalesces characters at each insertion point.
2. `compile_ui_source` collects component definitions and item
   templates, compiles the mounted body against the manifest and
   validates the parts through `acacia-ui-core`.
3. `describe_ui_source` reads the same tree for the editor.

## Invariants and decisions

1. Parsing is separate from compiling, so a caller that describes and
   compiles one document reads one tree.
2. The editor preview and the import run the same compile and write
   the same bytes; preview diagnostics are the import errors.
3. Component definitions, parameters, slots and templates never
   reach the compiled document: a component tag becomes a copy of its
   body, and a template compiles once as a subgraph the root never
   walks to.
4. `assemble_authoring_manifest` is the only assembly: it always adds
   the core and style fragments, and a package fragment only when the
   build selected the package. A document using a package element
   fails to compile without it, and a package cannot shadow a core
   element.
5. Compiling and describing write compiled documents, so they sit
   behind `authoring`; parsing and manifest assembly do not, and a
   game-linked crate may use them.
6. Styles compile in tree order, as a browser cascades them. An
   imported file's styles sit at its first
   `<link rel="acacia-component">`, as HTML Imports place them, and
   each `<link rel="stylesheet">` records its place among the inline
   styles. The loader keeps which link loaded which file for this.
   Each member of a selector list retains its own specificity.
   A page without `<!DOCTYPE html>` is refused as `MissingDoctype`, so
   every page lays out in standards mode; html5ever's quirks verdict on
   the entry document decides, so a legacy quirks doctype is refused too.
7. `class`, `acacia-on` and `acacia-on-stop` split on ASCII whitespace
   only, as HTML splits a set of space-separated tokens.
8. Every text node compiles, whitespace-only runs included, so the
   resolved CSS `white-space` decides what renders. Whitespace inside an
   `<svg>`, which renders no character data, is left out, and whitespace
   alone does not fill a component's default slot.

## Dependencies

- `acacia-ui-core` (compiled parts, validation), `acacia-ui-style`
  (CSS), `acacia-ui-api` (manifest types), `acacia-api-desc`,
  `acacia-core`, `html5ever`, `markup5ever`, `thiserror`.
- Dependents: `acacia-ui-authoring`, `acacia-ui-import`,
  `acacia-ui-editor`, `acacia-ui-ffi` and `acacia-ui-mount` (optional),
  `acacia-editor-build`, `acacia-build`, `acacia-editor-app`,
  `acacia-runtime` (with its `acacia-ui` feature), `acacia-tween` and
  `acacia-video`; `acacia-ui-input` at build time.

## Features

- `authoring`: exposes `compile` and `descriptor` and turns on
  `acacia-ui-core/authoring`. Turned on by the tooling hosts that
  compile documents (`acacia-ui-import`, `acacia-ui-editor`,
  `acacia-editor-build`, `acacia-build`, `acacia-editor-app`), by
  `acacia-runtime` only under `test-support`, and by build scripts and
  tests. It is a tooling feature under `edge-feature-purity`.

## Testing

- `src/tests/compile/`: attributes, identity, bindings, components,
  slots, collections, tables, panels and selects.
- `src/tests/parity/`: preview and import name the same elements,
  agree on packages and bindings, write the same bytes, and refuse
  stale bytes.
- `src/tests/manifest/`: the engine surface is always present, package
  conflicts are refused, and `authoring/manifest.txt` matches.
- `src/tests/source/`, `src/tests/descriptor/`.
- Step: `breadth.acacia-ui-compiler`.

## Entry points

- `compile_ui_document` and `compile_ui_source`, called from
  `acacia-ui-import` and `acacia-ui-editor`.
- `assemble_authoring_manifest`, called from `acacia-ui-authoring`,
  `acacia-ui-editor`, `acacia-editor-build` and build scripts.
