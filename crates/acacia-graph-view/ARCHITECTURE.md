# acacia-graph-view

The player side of a graph: the immutable, decode-only `GraphView` asset
an importer bakes from an authored graph, its loader, and the transient
view state (pan, zoom, selection, hover, telemetry) a game shows it with.

Package: `acacia-graph`. Zone: runtime.

## Responsibilities

- Owns the `GraphView` asset (`acacia.graphview.graphview`), its decoding
  and full validation, and `GraphViewLoader` for `.acaciadata` files.
- Owns `GraphViewer`, the component that holds a `Handle<GraphView>` and a
  `GraphViewState`, and the shared canvas `geometry`.
- Holds no authoring model, encoder, topology edit or source parser. The
  encoder lives in `acacia-graph-view-build`; the UI projection in
  `acacia-graph-view-ui`.

## Layout

| Module | Responsibility |
|---|---|
| `model`, `ids` | `GraphView` and its nodes, ports, edges, variables, groups and notes behind read-only accessors; `GraphViewDescriptor`; UUID ids and `GraphViewElementId` |
| `payload` | `RawGraphView` and the other `Raw*` serde payload types, public so the build crate can construct them |
| `validation`, `decode` | `TryFrom<RawGraphView>` with size, string, id, geometry, colour and reference checks; `decode_graph_view_asset` with its `MAX_ASSET_BYTES` cap |
| `loader` | `GraphViewLoader` and `GraphViewPlugin`, which registers it |
| `state`, `component` | `GraphViewState` (pan, zoom, selection, hover, per-element `GraphViewTelemetry`); `GraphViewer` |
| `geometry` | `GraphViewport`, `GraphCanvasTransform`, `GraphNodeBoxMetrics`: pan and zoom projection and port anchors, shared with `acacia-graph-editor` |

## Key types

- `GraphView`: the baked presentation of one graph. Every field is
  private; the only constructors are `decode_graph_view_asset` and
  `TryFrom<RawGraphView>`, both of which validate.
- `GraphViewState`: presentation state keyed by baked element ids; it can
  target only elements the asset holds.
- `GraphViewTelemetry`: per-element runtime data (status, progress,
  activity, value preview, diagnostic, accent colour) a game sets to show
  a graph running.

## Invariants and decisions

1. One-way: the crate decodes and never encodes. A `GraphView` that exists
   has passed validation: no nil or duplicate ids, finite geometry with
   non-negative sizes, finite colours, valid descriptor keys and resolved
   references.
2. Decoding is bounded: asset size, string lengths and collection counts
   have fixed maximums, so a hostile file fails instead of allocating.
3. View state never alters topology. `GraphViewState::retain_for_asset`
   drops selection, hover and telemetry for elements missing from a
   reloaded asset.
4. Descriptor labels and colours are presentation hints; keys carry the
   domain meaning.

## Dependencies

- `acacia-binary` (typed payload decoding), `acacia-core` (`Asset`, port
  and variable enums), `acacia-ecs`, `acacia-app`, `acacia-loader`.
- Never `acacia-graph`, `acacia-graph-view-build`, `toml` or `toml_edit`
  (held by `runtime_view_manifest_excludes_authoring_and_encoder_crates`).
- Dependents: `acacia-graph-view-ui`, `acacia-graph-view-build`,
  `acacia-graph-editor` (geometry), `acacia-import` (with its
  `acacia-graph` feature), `acacia-acceptance`; `acacia-graph-import` in
  its tests.

## Testing

- `tests/integration/main.rs` guards the boundary: the manifest and public
  sources hold no authoring or encoding tokens, and `cargo tree` shows
  `acacia-runtime` with `acacia-graph` reaching this crate but not
  `acacia-graph`, the encoder, `acacia-import` or `acacia-editor`, and
  `acacia-editor` without the graph package reaching none of the graph
  crates.
- Round-trip and validation tests live in `acacia-graph-view-build`.
- Steps: `breadth.acacia-graph-view`.

## Entry points

- `GraphViewPlugin`, added by `GraphViewUiPlugin` in
  `acacia-graph-view-ui`.
- `decode_graph_view_asset`.
