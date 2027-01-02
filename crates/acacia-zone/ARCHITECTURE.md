# acacia-zone

Zones: 2D and 3D regions whose `ZoneProfile` assets hold typed
overrides that other engine systems declare, plus the per-world
registry of those override types, the prepared zone snapshots, and the
point queries that blend every zone covering a point into one value.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns the `Zone2D` and `Zone3D` node components, their shapes and
  falloff curves, and `ZoneGeometry2D`/`3D` with projection and bounds.
- Owns `ZoneOverrideRegistry`, the `ZoneOverride` trait, `ZoneType`
  bindings and `ZoneRegistration` batches. A zone type registers a
  `SettingSchema` from `acacia-core` with a `ZoneResolveMode`; the
  setting model itself (`SettingSchema`, `SettingField`, `SettingValue`,
  `SettingBlock`, `SettingOverride`, `SettingBlend`) lives in `acacia-core`.
- Owns the `ZoneProfile` asset, its binary document and its loader.
- Owns the `Zones` resource (snapshots, layer names), point queries
  (`ZoneQueryBuffer`, `ZoneHit`, `ZoneContribution`), `ZoneLayerMask`.
- Knows no consumer: render, post, material, environment and audio
  crates register their own override types and query this crate.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Module wiring and crate-level re-exports |
| `zone`, `zone2d`, `zone3d` | The components, their node descriptors, shape groups and `Falloff` (`OptionalCurveField`) |
| `geometry2d`, `geometry3d` | Shapes, shape validation, `parry` geometry, `PlacedZone2D`, `PlacedZone3D` |
| `registry`, `native_schemas` | Registry, bindings, batches; native schema records and the `__private` items the derive uses |
| `resolve_mode`, `field_block` | `ZoneResolveMode`; building a `SettingBlock` from a `ZoneType` |
| `profile`, `profile_document`, `loader` | `ZoneProfile`; the document codec; `ZoneProfileLoader` for `.acaciadata` |
| `snapshot` | The `Zones` resource: per-dimension change tracking, the committed snapshots, the layer names |
| `query`, `hit`, `resolve`, `evaluate` | Hits, `ZoneHit` and falloff; ordered and normalized resolution; `Zones::query_3d`, `Zones::evaluate_3d` and the 2D pair |
| `layer_mask`, `error`, `validation` | `ZoneLayerMask`; `ZoneError`, `ZoneErrorCode`; shape and falloff checks |
| `src/script.rs`, `src/engine.rs` | Script API re-exports with the `ZoneOverride` derive; engine install, prepare and world queries, registry construction and batches, profile authoring, load/publish, descriptor registration, snapshot, profile decode and query helpers |

## Key types

- `ZoneOverrideRegistry`: a world resource holding the inventory, every
  schema sorted by type name with its owner, at an epoch; scripts only
  `register` the type they declare.
- `ZoneType<T>`: a binding of one override type to its inventory slot,
  with the codec of `T` and the type's `ZoneResolveMode`; `bind` gives the
  untyped `SettingBlock` form.
- `ZoneProfile`: the asset (`TYPE_NAME` `acacia.zone.zoneprofile`): the
  stored field tables by type name, the blocks compiled against the
  inventory, and a revision that advances on each edit. Scripts read it;
  the editor and engine build it with `engine::insert_zone_override`. `engine::ZoneProfileHandle` reads and sets a zone's loaded profile.
- `SettingBlock` (core): one type's values, each a `SettingOverride`
  whose `overrides` flag says whether the zone sets that field.
- `ZoneSnapshot3D` (and 2D): the prepared zones at a revision, global rows
  and rows with bounds grown by the blend distance and their falloff.
  `ZoneQuery3D` holds one point's `ZoneHit`s (`hits`, `hits_into`).

## Flow

`engine::install_zones` adds the registry, the components, `Zones`
(with the world's `ZoneLayerNames`, refreshed at each prepare) and,
with an `AssetServer`, the profile loader. Systems register their
override types in a batch per owner; generated native schemas arrive
through `register_zone_schema_records`. `prepare_zones`, which frame
planning in `acacia-material` and `acacia-render2d` calls, rebuilds the
rows of zones and transforms that changed, recompiles profiles when a
profile's state or revision or the registry epoch changed, and publishes
the next snapshot revision; with nothing changed the snapshot stays.
A query skips rows outside its layer mask or the grown bounds, projects
the point onto the rest, and takes the factor as the weight times 1
inside, then the `falloff` curve (clamped to 0 to 1) at the fraction of
the blend band, or a linear fall to 0 without one (`RawZoneRow::factor`).
Hits sort by priority, global before bounded at a tie, then by entity.
`resolve` starts from the caller's base value. Ordered types apply each
overriding field in hit order, Lerp by the factor and Step once the
factor reaches 0.5. Normalized types split weight from the highest
priority down, each priority group sharing what is left, then Lerp
fields take the weighted sum with the base holding the rest, and a Step
field takes the heaviest source of at least 0.5 that outweighs the base.

## Invariants and decisions

1. Bad zone data never fails a frame, and setters refuse it. A non-finite weight or blend
   distance, invalid geometry, or a shape without an active global
   transform leaves the zone out with a `tracing` warning; a weight
   outside 0 to 1 is clamped, a negative blend distance is a hard edge,
   a falloff not normalized over 0 to 1 fades linearly, and a missing or
   failing profile leaves the zone with no overrides.
2. Each type name has one owner, and one batch is pending at a time. A
   commit replaces only its owner's schemas, recompiles every live
   profile and advances the epoch when anything changed. Dropping a
   `ZoneRegistration` aborts it; `unregister` commits an empty batch.
3. A binding from an earlier epoch or another world fails `StaleBinding`.
4. An authoring registry keeps a profile's blocks for types nobody has
   registered. A runtime registry fails such a profile with
   `UnavailableContent`, and a commit that would do so to a live one fails.
5. Value rules belong to `acacia-core`'s `SettingSchema`. A value out of
   its rules, or the values `ZoneOverride::conflicts` names, drop on
   load with a warning naming zone and field; encoding refuses them.
   Colours blend in linear light; normalized results clamp.
6. The profile document refuses unknown keys, a duplicate type block or
   field, and an unknown field of a registered type; a former field name
   resolves to its field.
7. Preparation bakes scale and refuses a zero axis a shape needs;
   circles and spheres scale by the largest axis. Polygons need three
   distinct, non-collinear vertices, hulls four points with volume.
8. `ZoneSnapshot2D::query_into` fails with `InsufficientCapacity` instead of growing its
   `ZoneQueryBuffer`, whose script-chosen capacity `new` and `reserve` reserve fallibly: a
   refused size fails with `InvalidValue`, the buffer unchanged. No `unsafe`.

## Dependencies

- Workspace: `acacia-api-desc`, `acacia-binary`, `acacia-core`,
  `acacia-curve`, `acacia-derive`; `acacia-ecs`, `acacia-loader`, `acacia-node` and
  `acacia-scripting-core` without default features. External: `glam`,
  `linkme`, `serde`, `tracing`; `parry2d` and `parry3d` by dimension.
- `dependency_contract` (`zone_core_excludes_render_audio_and_physics`)
  keeps every first-party audio (but `acacia-audio-plugin-api`), GPU,
  light, material, physics, post, render, RHI, shader and VFX crate,
  every Rapier crate, and `ash`, `cpal`, `metal`, `naga` and `wgpu` out
  of the non-dev closure; `zone_geometry_dependencies_use_minimal_pinned_point_queries` keeps
  `parry2d` and `parry3d` optional, pinned to 0.31.1, and limited to the
  `alloc` and `required-features` features.
- Edge feature purity (`crates/acacia-engine-packages/src/feature_sync/contracts/edge_feature_purity.rs`) flags a game-linkable edge that turns on `authoring` here.
- Dependents: 18 crates: the render, post, material, environment and audio
  crates, `acacia-runtime`, `acacia-build`, `acacia-scripting-ffi`, `acacia-zone-editor`.

## Features

- `dimension-2d`, `dimension-3d` (default): `Zone2D` or `Zone3D`, its
  `parry` geometry, snapshots and queries. With neither, the registry,
  schemas, profiles and layer masks remain.
- `authoring`: registries and profiles keep unknown types by default,
  `engine::encode_zone_profile`, and the descriptors' authoring codecs;
  turns on `authoring` in `acacia-api-desc`, `acacia-binary`, `acacia-node`.

## Testing

- `src/tests/`: one file per area, compiled with both dimensions, and the geometry tests per
  dimension. A counting allocator from `acacia-benchmark-support` checks that a reused query buffer
  allocates nothing and that resolution allocations stay bounded, and refuses a large buffer.
- `breadth.acacia-zone` runs the tests with the default features; the
  feature-coverage rows check each feature on Linux, macOS and Windows.
- `formal.reachability.benchmark-workloads` compiles `benches/zone_budget.rs` and `benches/zone_budget_wall.rs`.

## Entry points

- `engine::{install_zones,prepare_zones,query_zones_3d,evaluate_zones_3d}` and the 2D pair, `ZoneSnapshot3D::query_into`, `engine::{load_zone_profile,publish_zone_profile}`.
- `script::ZoneOverride` (the `acacia-derive` derive) with `ZoneOverrideRegistry::register`.
- `script`: zone components, shapes, profiles, queries, `Zones`, the registry and override traits.
