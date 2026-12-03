# acacia-graph-view-build

The build side of the `GraphView` asset: mutable snapshot types an
importer fills from an authored graph, and the deterministic encoder that
turns one into the bytes `acacia-graph-view` decodes.

Package: `acacia-graph`. Zone: tooling.

## Responsibilities

- Owns `GraphViewSnapshot` and its element snapshots, and
  `encode_graph_view_asset`.
- Owns `GRAPH_VIEW_ENCODER_VERSION`, which `acacia-graph-import` puts in
  each graph's import action variant, so an encoder change reimports.
- Keeps the encoder out of players: runtime code depends on
  `acacia-graph-view`, which cannot encode.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The snapshot types, `GraphViewEncodeError`, `encode_graph_view_asset` and its mapping onto the `Raw*` payload types of `acacia-graph-view`; re-exports the view id types |

## Key types

- `GraphViewSnapshot`: one graph's presentation as plain data: domain,
  title, nodes with ports, edges, variables, groups and notes.
- `GraphViewEncodeError`: `InvalidSnapshot` when the result would not
  decode, `Encode` when the typed payload fails.

## Invariants and decisions

1. Canonical bytes: nodes, groups and notes sort by id, ports and
   variables by authored order then id, edges by order then id, group
   members by id. Equal snapshots give equal bytes whatever their vector
   order, so import caching is deterministic.
2. Every encode decodes its own output through
   `decode_graph_view_asset` before returning, so an invalid reference or
   geometry fails the import instead of reaching the asset cache.

## Dependencies

- `acacia-graph-view` (payload types, validation), `acacia-binary` with
  `authoring` (typed payload encoding), `acacia-core`.
- Dependent: `acacia-graph-import`.

## Testing

- `tests/integration/main.rs`: binary round-trip of every element kind,
  canonical output across input order, rejection of invalid topology, and
  view state targeting only baked elements.
- Steps: `breadth.acacia-graph-view-build`.

## Entry points

- `encode_graph_view_asset`, called from
  `crates/acacia-graph-import/src/acaciadata_graph/view.rs`.
