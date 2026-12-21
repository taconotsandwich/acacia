# acacia-ui-compiler

The UI document compiler: parses authored HTML markup, validates it
against the assembled authoring manifest, and compiles it into a
standard `NodeAsset` carrying UI document, element, text, and template
components.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Holds the engine's only HTML parse (`parse_ui_source`, on
  `html5ever`), producing an authored source tree with line ranges and
  no runtime state.
- Resolves `<link rel="acacia-component">` imports into one source
  document (`load_ui_source`, `resolve_ui_source`).
- Compiles elements, identities, bindings, `<acacia-component>` node
  instances, slots, item templates, tables, select popups, and inline
  CSS into a `UINodeDocument` / `NodeAsset`, reporting every problem as
  `UICompileErrors`.
- Describes a document for the editor (`describe_ui_document`): its
  elements, attributes, bindings, components, and packages.
- Assembles the authoring manifest from the engine's fragments and the
  selected packages' fragments.

## Layout

| Module | Responsibility |
|---|---|
| `src/source.rs`, `src/source/` | source tree, html5ever sink, component imports, resource links |
| `src/compile.rs` | `compile_ui_document`, `compile_ui_source`, `compile_ui_node_document`, `compile_ui_source_document` |
| `src/compile/elements.rs`, `src/compile/binding.rs` | element identity, text nodes, attributes, property and `acacia-bind-style` bindings |
| `src/compile/component.rs`, `src/compile/expand.rs`, `src/compile/slot.rs` | component definitions, node-instance expansion with `remap_descendant_id`, slot projection |
| `src/compile/template.rs`, `src/compile/table.rs` | item templates and tables |
| `src/compile/select.rs`, `src/compile/panels.rs` | select option and optgroup popups, leading `button`, `acacia-tabs`, and `acacia-split-view` checks |
| `src/compile/styles.rs` | inline `<style>` validation/URL rebasing and stylesheet links in tree order, `style` attributes |
| `src/descriptor.rs` | `UIDocumentDescription`, `UIAttributeRole`, `UIBindingTargetDescription` |
| `src/diagnostic.rs` | `UICompileError`, `UICompileErrorKind`, `UICompileErrors` |
| `src/manifest.rs` | `assemble_authoring_manifest`, `AUTHORING_MANIFEST_PATH` |
| `authoring/manifest.txt` | the committed engine authoring surface |

## Key types

- `UISourceDocument` / `UISourceElement`: authored markup tree.
- `UICompileErrors`: every rejection, each with its source location.
- `UIDocumentDescription`: the compiler's answer to what a document
  offers an author.
- `UINodeDocument` (re-exported from `acacia-ui-core`) and
  `acacia_node::NodeAsset`: the compiled output.

## Flow

1. `parse_ui_source` (or `load_ui_source` with imports) builds the
   source tree. The sink honors HTML insertion locations, including
   foster parenting, and coalesces characters at each insertion point.
2. `compile_ui_source_document` collects component definitions and item
   templates, compiles the mounted body against the manifest, validates
   the `UINodeDocument` through `acacia-ui-core`, and
   `compile_ui_source` encodes it into a `NodeAsset`.
3. `describe_ui_source` reads the same tree for the editor.

## Invariants and decisions

1. Parsing is separate from compiling, so a caller that describes and
   compiles one document reads one tree.
2. The editor preview and the import run the same compile and write
   the same `NodeAsset` bytes; preview diagnostics are the import
   errors.
3. Component definitions, parameters, slots, and `<template>` wrappers
   do not reach the mounted hierarchy: each `<acacia-component>` use
   site expands into deterministic remapped node UUIDs carrying
   `UINodeInstanceRef` provenance, and each `<template>` compiles once
   as a detached subtree.
4. `assemble_authoring_manifest` is the only assembly: it always adds
   the core and style fragments, and a package fragment only when the
   build selected the package. A document using a package element
   fails to compile without it, and a package cannot shadow a core
   element.
5. Compiling and describing sit behind `authoring`; parsing and
   manifest assembly do not.
6. Styles compile in tree order as a browser cascades them. An imported
   file's styles sit at its first `<link rel="acacia-component">`, and
   each `<link rel="stylesheet">` records its place among inline
   `<style>` blocks. A page without `<!DOCTYPE html>` or with a quirks
   doctype is refused as `MissingDoctype`.
7. `class` splits on ASCII whitespace only, matching HTML token lists.
8. Every text node compiles, whitespace-only runs included, so resolved
   CSS `white-space` decides what renders. Whitespace inside `<svg>` is
   omitted, and whitespace alone does not fill a component's default
   slot.

## Dependencies

- `acacia-node`, `acacia-ui-core`, `acacia-ui-style`, `acacia-ui-api`,
  `acacia-api-desc`, `acacia-core`, `html5ever`, `markup5ever`,
  `thiserror`, `uuid`.
- Dependents: `acacia-ui-authoring`, `acacia-ui-import`,
  `acacia-ui-editor`, `acacia-editor-build`, `acacia-build`,
  `acacia-editor-app`, plus test/dev dependents.

## Features

- `authoring`: exposes `compile` and `descriptor` and turns on
  `acacia-ui-core/authoring` and `acacia-node/authoring`. It is a
  tooling feature under `edge-feature-purity`.

## Testing

- `src/tests/compile/`: attributes, identity, bindings, components,
  slots, collections, tables, panels, and selects.
- `src/tests/parity/`: preview and import name the same elements, agree
  on packages and bindings, write the same `NodeAsset` bytes, and
  refuse corrupted or raw HTML bytes.
- `src/tests/manifest/`: engine surface, package conflicts, and
  `authoring/manifest.txt` sync.
- `src/tests/source/`, `src/tests/descriptor/`.
- Step: `breadth.acacia-ui-compiler`.

## Entry points

- `compile_ui_document`, `compile_ui_source`,
  `compile_ui_node_document`, and `compile_ui_source_document`, called
  from `acacia-ui-import` and `acacia-ui-editor`.
- `assemble_authoring_manifest`, called from `acacia-ui-authoring`,
  `acacia-ui-editor`, `acacia-editor-build`, and build scripts.
