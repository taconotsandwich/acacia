# acacia-animation2d-import

The import worker's typed-data importers and mesh baker for 2D animation: it
bakes authored `.acaciadata` sprite clips, 2D skeletons, skins, skeletal
animation clips, and 2D montages into the stored payloads `acacia-animation2d`
loads, and extracts weighted 2D sprite meshes from RGBA silhouettes.

Package: `acacia-animation2d`. Zone: tooling.

## Responsibilities

- Owns the typed-data importers for `acacia.animation2d.spriteanimationclip`,
  `acacia.animation2d.skeleton2d`, `acacia.animation2d.skin2d`,
  `acacia.animation2d.animationclip2d`, and `acacia.animation2d.montage`.
- Owns `mesh_baker` for silhouette contour extraction, constrained Delaunay
  triangulation, and smooth inverse-distance bone auto-weighting.
- Holds no runtime playback or codec definitions of its own: stored asset
  types, compilers, and validators come from `acacia-animation2d`, playback
  helpers from `acacia-animation-core`, and binary payload envelopes from
  `acacia-binary` and `acacia-import-support`.

## Layout

| Module | Responsibility |
|---|---|
| `sprite_animation_clip` | `SpriteAnimationClipDocument` (schema `acacia.sprite_animation_clip`) importer |
| `skin_document` | Shared TOML attachment, vertex, pose, color, and enum helpers |
| `skeleton2d` | `Skeleton2DDocument` (schema `acacia.skeleton_2d`) importer |
| `skin2d` | `Skin2DDocument` (schema `acacia.skin_2d`) importer |
| `animation_clip2d`, `animation_clip2d/timelines` | `AnimationClip2DDocument` (schema `acacia.animation_clip_2d`) importer and timeline validators |
| `montage2d` | `Montage2DImporter` (`acacia.animation2d.montage`) compiling `Montage2DSource` against imported `AnimationClip2D` dependencies |
| `mesh_baker`, `mesh_baker/cdt` | Marching-squares contour extraction, CDT mesh baking, bone weights |

## Key types

- `SpriteAnimationClipDocument`, `Skeleton2DDocument`, `Skin2DDocument`,
  `AnimationClip2DDocument`: strict TOML schemas validated with field paths.
- `Montage2DImporter`: typed-data importer for `acacia.animation2d.montage`.
- `SpriteMeshBakeOptions`, `BakedSpriteMesh2D`, `BoneSegment2D`,
  `MeshBakeError`: sprite-to-mesh contour baking and bone weighting API.

## Invariants and decisions

1. Every authored document is strict (`deny_unknown_fields`): unknown keys,
   wrong type or schema, non-zero format version, or invalid geometry/curve
   fields fail with the exact field path.
2. Every asset reference (`skeleton`, sprite, sequence frame, named skin,
   named clip, montage section clip) is declared in `references` and recorded
   as an output dependency.
3. Weighted attachment vertices sort `(SkinInfluence, bind_position)` pairs
   strongest-first in lockstep so `bind_positions` stays aligned with
   `SkinInfluences::new`.
4. `Skeleton2D`, `Skin2D`, and `AnimationClip2D` outputs validate through
   `acacia_animation2d::engine` (`skeleton_from_stored`, `skin_from_stored`,
   `clip_2d_from_stored`) and encode with `acacia_binary::typed_payload::encode`,
   matching their loaders byte for byte; `Montage2D` validates section ranges
   against decoded `AnimationClip2D` dependency durations.
5. `bake_sprite_mesh` enforces `MAX_MESH_BAKE_DIMENSION`,
   `MAX_CONTOUR_POINTS_2D`, and `MIN_INTERIOR_GRID_SPACING`, filters islands in
   linear spatial-grid passes, and emits boundary hull vertices first, Y-up CCW
   indices, and finite `[0..1]` UVs; `compute_auto_bone_weights` produces
   normalized strongest-first `SkinInfluences`.

## Dependencies

- `acacia-animation-core`, `acacia-animation2d` (`asset-data`, `authoring`),
  `acacia-asset` (`authoring`), `acacia-binary` (`typed-payload-encoding`),
  `acacia-core`, `acacia-import-core`, `acacia-import-support` (`sprite`),
  `acacia-value`, `earcutr`, `glam`, `serde`, `thiserror`.
- Dependent: `acacia-import`, behind its `acacia-animation2d` feature.

## Testing

- Unit tests in `src/tests/{sprite_animation_clip,skeleton2d,skin2d,
  animation_clip2d,montage2d,mesh_baker}/mod.rs` cover loader round-trips,
  field-path validation errors, montage section bounds, contour mesh baking,
  and bone auto-weighting.
- Steps: `breadth.acacia-animation2d-import`.

## Entry points

- `register`, called by `crates/acacia-import/src/worker/builtins/packages.rs`
  when `acacia-animation2d` is enabled.
- `bake_sprite_mesh`, `compute_auto_bone_weights`, `compute_bind_positions`.
