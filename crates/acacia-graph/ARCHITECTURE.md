# acacia-graph

The authoring model every node graph shares: the `GraphDocument` source
format, the schema a graph domain declares, transactional editing,
validation, clipboard fragments and the compiler contract. It holds no
runtime execution, editor shell or file writer.

Package: `acacia-graph`. Zone: runtime.

## Responsibilities

- Owns the domain-neutral graph document (`.acaciadata`, `type = "Graph"`,
  `schema = "acacia.graph"`), its parsing with exact source fidelity
  and its surgical write-back.
- Owns the editing model: `GraphCommand`, `GraphTransaction`, the change
  sets editors redraw from, and core validation.
- Defines the contracts a domain implements: `GraphSchemaProvider` (what
  authors see, extra rules, connection policy), `GraphLiveAdapter` (live
  runtime overlay mapping), `GraphNodePreviewProvider` (inline node
  previews) and `GraphCompiler` (graph to runtime bytes). Domains live
  elsewhere: `acacia-animation3d`, `acacia-behavior`, `acacia-shader` with `acacia-material`,
  `acacia-audio-source-graph`.
- Depends on no runtime, scripting, bindgen, editor, import or UI crate
  (`acacia-dev-policy` `dependency_contract::boundaries`).

## Layout

| Module | Responsibility |
|---|---|
| `document`, `ids`, `value` | `GraphDocument` and its nodes, ports, edges, variables, groups and notes; UUID ids (`NodeId`, `PortId`, ...) and `GraphElementId`; `GraphValue` and `PropertyMap` |
| `descriptor`, `schema`, `action`, `registry` | Port, property, node-kind, edge-kind and type descriptors; `GraphSchema` with templates, settings, variable types, point surfaces, node previews (`GraphNodePreviewSpec`) and subgraphs (`GraphSubgraphSpec`, `GraphSubgraphDescriptor`); `GraphContextTarget`, `GraphContextAction`, `GraphActionOutcome`, `GraphActionError`; `GraphSchemaProvider`; the descriptor registries |
| `command`, `transaction`, `change` | `GraphCommand` and its application (`src/command/paste.rs`, `src/command/hierarchy.rs`); `GraphTransaction`, `GraphPreview`, `GraphCommit`, `CoalesceKey`; `GraphChangeSet` and `GraphChangeHints` |
| `validation`, `diagnostics` | `validate_core` and `validate_core_result`; `GraphDiagnostic` codes and `GraphQuickFix` |
| `source` | `GraphSourceDocument`: original bytes, `toml_edit` syntax, `GraphSourceIndex` spans; `GraphSourceEdit` splices; `apply_document_change` (`src/source/splices.rs`, `src/source/empty_arrays.rs`) |
| `clipboard` | `GraphFragment` under `GRAPH_CLIPBOARD_MIME`, cut from a selection and pasted back |
| `session_id`, `live`, `preview` | `GraphSessionId` open-session handle; live-state overlay types (`GraphLiveState`, `GraphLiveStatus`, `GraphNodeLiveState`, `GraphEdgeLiveState`, `GraphLiveSnapshot`, `GraphLiveReading`) and plugin `GraphLiveAdapter`; inline node preview types (`GraphNodePreviewRequest`, `GraphNodePreviewPayload`, `GraphNodePreviewAnswer`) and `GraphNodePreviewProvider` |
| `compiler` | `GraphCompiler`, `GraphCompileContext` (target, asset resolver, optional source asset, dependencies, diagnostics), `GraphCompileOutput`, `GraphCompilerRegistry`; `GraphCompileContext::graph` reads another Graph asset's source through the `GraphAssetResolver`, which refuses by default, and records it as a dependency |

## Key types

- `GraphDocument`: the typed model of one graph. Nodes carry a `kind`
  `DescriptorRef`, properties, ports and an optional parent and order;
  edges join an output `GraphEndpoint` to an input. Unknown data rides in
  `extensions` (`OpaqueTable`).
- `GraphSourceDocument`: a parsed document kept with its exact bytes, so
  opening a graph never reformats it.
- `GraphTransaction`: a batch of commands over a candidate copy of a
  document at a known revision; it ends as a `GraphCommit` (before, after,
  changes) or a `GraphCancelled`.
- `GraphSchema`: everything an editor needs to build palettes, nodes,
  edges and fresh assets without knowing the domain.
- `GraphCompiler`: one per domain, keyed by its `DescriptorKey` in a
  `GraphCompilerRegistry`.

## Flow

1. An importer or editor parses source with `GraphSourceDocument::parse`;
   `validate_core` runs on the result.
2. An edit begins a `GraphTransaction` at the document's revision,
   applies `GraphCommand`s to the candidate, can `preview` the change set,
   and commits. `GraphCommit::can_coalesce_with` merges consecutive
   commits that share a named `CoalesceKey`.
3. The committed document goes back to source through
   `apply_document_change`, which replaces only changed blocks, appends
   created ones and reparses the result.
4. An importer hands the document to the domain's `GraphCompiler` with a
   `GraphCompileContext`; the output is a typed byte payload plus the
   dependencies and diagnostics the context recorded.

## Invariants and decisions

1. Core validation gates every state change: a transaction refuses an
   invalid starting document, `apply_all` and `commit` refuse an invalid
   candidate, and `GraphSourceEdit::commit` reparses and validates. A
   command batch is atomic: any error leaves the candidate and the command
   list unchanged.
2. Source fidelity: untouched blocks keep comments, formatting and
   unknown keys byte for byte. Blocks are matched by element id, never by
   position.
3. Every id is a UUID; nil and duplicate ids are errors, and a
   `DescriptorRef` id must match its key (`graph.descriptor_id_mismatch`).
4. Only `GRAPH_FORMAT_VERSION` loads. Values and extensions must be
   finite.
5. A domain adds rules through `GraphSchemaProvider::validate` and
   `connection_policy`; the default policy is `exact_type_connection`.
   `GraphSchema::validate` enforces descriptor ids, unique keys, valid
   templates, declared port and edge `port_types` against `types`, and
   declared node kinds and properties for point surfaces, previews and
   subgraphs.
6. Registries refuse a second provider or compiler for one domain key;
   `GraphCompilerRegistry::domains` lists the registered compiler domains.

## Dependencies

- `acacia-api-desc` (descriptor keys and refs), `acacia-core` (`AssetId`,
  `PortDirection`, `PortCapacity`, diagnostic severity); `toml` and
  `toml_edit` for source.
- Domain crates reach it through their `graph-authoring` features, which
  `edge-feature-purity` keeps off every game-linked edge.
  `acacia-dev-policy` holds that `acacia-runtime`,
  `acacia-script-cs`, `acacia-script-host`, `acacia-script-rs`, `acacia-scripting-core` and
  `acacia-scripting-ffi` depend on it only for tests.
- Dependents: `acacia-graph-import`, `acacia-graph-editor`,
  `acacia-editor-rs`, `acacia-animation3d`, `acacia-animation3d-editor`,
  `acacia-behavior`, `acacia-shader`, `acacia-material`,
  `acacia-audio-source-graph`, `acacia-audio-device`, `acacia-audio-workspace-editor`,
  `acacia-audio-media-editor` and `acacia-import`.

## Testing

- `tests/integration/`: one binary over schemas, registries, validation
  (with `proptest`), transactions (hierarchy, paste), compiler contracts,
  source round-trips and splices. Fixtures
  in `tests/fixtures/` (`minimal`, `rich`, `unknown`, `corrupt`).
- `src/tests/ids`, `src/tests/change`, `src/tests/schema`, `src/tests/action`,
  `src/tests/live` and `src/tests/preview` are unit tests.
- Steps: `breadth.acacia-graph`.

## Entry points

- None; a library. Domains register `GraphSchemaProvider`s with the
  editor and `GraphCompiler`s with `acacia-graph-import`.
