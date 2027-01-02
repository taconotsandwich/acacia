# acacia-node

Node files, the engine's scene and prefab format: the `NodeFile` model,
its packed binary form, the component registry that decodes each
component by descriptor id, loading and instancing into a `World`, node
instance expansion, and `NodePlugin` with asynchronous loads.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `NodeFile`, `NodeHeader` and `NodeData`: format version
  `NODE_FILE_FORMAT`, per-node UUID, name, parent, `dimension` (general,
  2D or 3D), transform, components and script tables.
- Owns the packed form in `binary`: `read_binary` in every build,
  `write_binary` with `authoring`.
- Owns the `NodeComponent` trait (derived through `acacia-derive`),
  `NodeComponentDescriptor` and `NodeComponentRegistry`, keyed by name,
  `DescriptorId` and descriptor key, with component groups.
- Owns loading and instancing (`load_node_file`, `instantiate_node_file`),
  the rule of what a role holds (`NodeRole`, `nodes_outside_role`,
  `NodeLoadPolicy`), `NodeDimension` and the dimension edge rule.
- Owns node instance expansion (`expand_all_instances`, overrides, and the
  script and component node references inside expanded subtrees),
  `NodePlugin`, `LoadedNodeRegistry`, `load_registered_node_file`,
  `NodeLoadOperation`, `load_node_async`, `unload_node` and `ScenePreparers`.
- With `authoring`: `parse_node_file`, `save_node`, `NodeWatch`, `three_way_merge`,
  `canonicalize_node_components`, `LazyNodeFile`.

## Layout

| Module | Responsibility |
|---|---|
| `file` | `NodeFile`, `NodeData`, `UI_DOCUMENT_COMPONENT`, `transforms`, `metadata`, `fields` (`normalize_component_field_value`), reference tables (`SerializedReferenceError`), `stable_node_uuid`, `stable_component_payload` and `ComponentPayloadError` |
| `binary` | Packed format; `read`, `write` (`authoring`), `layout`, `read_layout`, `read_fault`, `entries`, `value_intern`, `references` (`node-references`), `scripts` |
| `node_component` | `NodeComponent`, `DescriptorField` (a `Color` is an RGBA array, white when absent; a `WindowId` its number), `DescriptorFieldGroup` with `OptionalEntityRefField` and `OptionalCurveField` (a scalar `Curve` in its serde table, absent when unset), the derive's registration glue; `with_optional_entity_ref`, `with_entity_ref_list` and `with_entity_ref_rows` wrap a registration so one `Entity` field, a list of them or one key of every row of a list of tables saves as node UUIDs, which spawning points at the copy's nodes, and resolves through `World::lookup_by_id`, an id naming no node failing the component |
| `registry` | `NodeComponentDescriptor`, `NodeComponentRegistry` (`get_by_stored_key` finds a component by any identity a file stores it under), `add_default_component` |
| `load` | `format`, `validation`, `node_name`, `components`, `common`, `tree`, `instantiate`, `remap`, `transforms` |
| `node_instance` | Instance expansion, override merging, script layer normalization |
| `plugin` | `NodePlugin`; runtime markers and dimensions, lifecycle, world I/O, readiness, preparation, tags, `role` (`NodeRole`, the roles a node and its children are in; `nodes_outside_role`, `remove_nodes` and `empty_node_references`, which builds, Play and the editor filter by), the asset references of a node file and `collect_value_asset_ids`, every asset id in a value without a schema, console |
| `operation` | `NodeLoadOperation`, `NodeLoadOpState` |
| `policy`, `name`, `error`, `instance` | `NodeLoadPolicy` and `UnloadedComponent`, what a game that runs from authored files leaves out or refuses because of its role; the name contract; `NodeError`; `NodeAsset`, `NodeAssetLoader`, `NodeInstanceSource` |
| `save`, `merge`, `canonicalize`, `lazy` (`authoring`) | TOML writing, which leaves out entities without an id and every subtree under an entity `World::is_left_out_of_copies` names, since the system that made it makes it again; `NodeWatch`, which follows a running world by its change stamps and saves again only the nodes whose id, name, dimension, transform, place in the tree, instance source, or component and script keys and enable bits may have changed, and those the caller names; the three-way merge, which writes the files' own text and marks every disagreement; descriptor-id form; skeleton reads |
| `reference_persistence` (`managed-scripting`) | Script reference tables |
| `engine`, `src/script.rs` | Cross-crate `NodeDimension` wire/serialized conversions, and `node_asset` and `node_asset_file`, which make and open a `NodeAsset`; opt-in script API re-exports |

## Key types

- `NodeData`: at most one transform, matching its `dimension`; a general
  node has none.
- `NodeComponentDescriptor`: the `ComponentDescriptor` with its seeded
  ids and field schema, a decoder that gives an absent field the component's default, so that
  `add_default_component` decodes an empty table, an optional asset dependency collector, and
  with `authoring` the encoder and default factory; `serde_with_default` builds the serde one.
- `NodeDimension`: a marker stamped on every node at creation and load,
  never inferred from the transform present.
- `NodeAssetLoader`: the `acacia-loader` loader of packed `.acacia`
  assets, producing `NodeAsset`.
- `NodeLoadOperation`: an asynchronous load over an asset group; states
  Loading, Ready, Queued, Complete, Failed and Cancelled; progress up to
  0.9 while assets load. Activation decodes its file again only if it changed.

## Flow

Authored TOML is parsed and validated with `parse_node_file`, rewritten
to descriptor ids by `canonicalize_node_components`, and packed with
`write_binary`. At runtime `NodeAssetLoader` reads the packed bytes.
`NodePlugin` ticks load operations in `EarlyUpdate`; `allow_activation`
queues a ready one, and `loaded_node_system` in `PostRender` processes
unloads and queued loads. A load leaves out what `NodeLoadPolicy` says,
normalizes script layers, validates ids, parents and dimensions, spawns entities,
decodes each component through the registry, and runs the `ScenePreparers`.
`PreRender` propagates 2D and 3D transforms in the `PropagateTransforms` set.

## Invariants and decisions

1. A load validates the whole file before it spawns; a later failure,
   a preparer's included, despawns every entity the load spawned.
2. A component that matches no registration fails the load with
   `UnknownComponent` unless `NodeLoadPolicy` leaves it out, and one the
   policy refuses with `DisabledComponent`. A missing script never fails it.
3. A parent edge is legal when either side is general or both share a
   dimension. `NodePlugin` installs `NodeGuardHooks` so the scripting
   write paths in `acacia-script-fields` apply the same rule.
4. Expanded instance ids are UUIDv5 of the instance root and source node
   (`remap_descendant_id`), so override keys resolve across loads. A
   source that includes itself fails with `CyclicInstance`.
5. `DESCRIPTOR_KEY` seeds every `DescriptorId` and field id, which baked
   assets and the managed side share.
6. The packed reader rejects a bad magic and checks every offset and
   count, so a corrupt file is a `NodeError`. Without `node-references`
   or `scripting`, a file carrying those tables is refused.
7. `forbid(unsafe_code)`; `no_std` with `alloc` without `std`.
8. `load_registered_node_file`, which the player, Play, scripts,
   asynchronous loads and the console use, tags each spawned entity
   with the file's `LoadedNodeOwner` and records its roots. Ownership
   follows the hierarchy: `World::set_parent` runs the `on_set_parent`
   hook of `NodeGuardHooks`, giving the moved subtree its new parent's
   owner or none; a node moved to the root keeps its own. Unloading a
   file despawns each entity it owns with its subtree; each
   `loaded_node_system` run drops roots that died or left the file and
   unloads a file left with none. A copy made at the root keeps its
   source's owner, and no copy is a loaded root.
9. Scene readiness waits only on assets the asset server owns: the
   references of node files, a UI document's left to the collector of
   `acacia-ui`, and what `SceneAssetReferences` collectors name. None
   names a data asset: the data store that owns it reads it at boot.

## Dependencies

- Workspace: `acacia-api-desc`, `acacia-app`, `acacia-binary`,
  `acacia-core`, `acacia-curve` (for `Curve` fields), `acacia-ecs`,
  `acacia-loader`, all without default features, and `acacia-derive`;
  `acacia-script-fields` with `scripting`, `acacia-console` with
  `console`, `acacia-paths` with `authoring`. External: `glam`, `serde`,
  `thiserror`, `tracing`, `uuid`, `xxhash-rust`; `serde_json`, `toml` and
  `toml_edit` with `authoring`.
- `dependency_contract` (`runtime_facing_crates_exclude_the_editor`)
  keeps the editor crates out of this crate's dependency closure.
- Edge feature purity (`crates/acacia-engine-packages/src/feature_sync/contracts/edge_feature_purity.rs`)
  flags a game-linkable edge that turns on `authoring` here.
- Dependents: about 70 crates: domain plugins, importers, `acacia-zone`,
  `acacia-runtime`, `acacia-build`, `acacia-cli` and the editor crates.

## Features

- `std` (default): `load_node_async`, scene readiness, the asset server.
  `console` (default): the `node.load` console command.
- `scripting`: script table decoding; off, files with script tables are
  refused. `managed-scripting` (default) adds C# script fields.
- `node-references` (default): the packed reference table codec.
- `dimension-2d`, `dimension-3d` (default): transforms and propagation.
- `authoring`: TOML, saving, merge, canonical form and lazy reads; turns
  on `managed-scripting` and both dimensions, with a separate packed codec.

## Testing

- `src/tests/`: per-module tests, with `proptest` load tests and
  dimension-gated save, load and instance fixtures.
- `tests/integration/main.rs`: dimension boundaries; phase gating and 2D nodes with
  `authoring`; `rust_scripting_boundary` with `scripting` and `dimension-2d`.
- `quality.node-component-diagnostics` runs `node_component_diagnostics.rs`
  against `tests/fixtures/node_component/` with `trybuild`.
- `breadth.acacia-node` (`authoring`); `isolation.{node-featureless-tests,node-scripting-only-tests,node-file-users-unified-check}`; `net.{node-spawn,native-node-spawn}`.

## Entry points

- `NodePlugin`, `load_registered_node_file`, `load_node_async`, `unload_node`, `load_node_file_into_world`, `instantiate_node_file`.
- `#[derive(NodeComponent)]`, `NodeComponentRegistry`; with `authoring`: `parse_node_file`, `save_node`, `three_way_merge`.
- `script`: opt-in script surface re-exporting `NodeAsset` and `NodeDimension`.
