# acacia-import-spine

Spine 4.2 `.atlas`, `.spine-json`, and `.skel` asset importer that converts
Spine skeletal rigs, skins, attachments, constraints, and animations into
Acacia's native `Skeleton2D`, `Skin2D`, `AnimationClip2D`, `Texture`,
`Sprite`, and `TextureAtlas` assets.

Package: `acacia-import-spine`. Zone: tooling.

## Responsibilities

- Parses LibGDX and Spine 4.2 `.atlas` text descriptors, including multi-page
  layouts, rotations, trim offsets, 9-slice splits, and PMA flags.
- Parses Spine 4.2 `.json` and `.skel` files into an intermediate
  representation (`SpineData`) with bounds caps on counts and explicit
  rejection of unknown or unverified sections.
- Converts `SpineData` and resolved atlas regions into validated
  `StoredSkeleton2D`, `StoredSkin2D`, and `StoredAnimationClip2D` payloads.
- Implements `acacia_asset::Importer` (`SpineImporter`) for `.spine-json` and
  `.skel` sources, baking page textures into ATEX (scaling sprite rects when
  target `max_texture_size` downscales a page, and normalizing heterogeneous
  sequence frames) and emitting sprite and atlas subassets through
  `acacia-import-support`.
- Holds no runtime playback or GPU rendering code.

## Layout

| Module | Responsibility |
|---|---|
| `atlas` | Spine 4.2 `.atlas` text parser and rotated UV remapping |
| `model` | Spine 4.2 IR types and `SpineFormatError` |
| `json`, `json/timelines` | Spine 4.2 `.json` skeleton, skin, attachment, and timeline parser |
| `skel`, `skel/attachments`, `skel/timelines` | Spine 4.2 `.skel` binary skeleton, skin, attachment, and timeline parser |
| `convert`, `convert/timelines` | Spine IR to Acacia `StoredSkeleton2D`, `StoredSkin2D`, `StoredAnimationClip2D` |
| `importer` | `SpineImporter`, settings schema, companion atlas discovery, subasset emission |

## Key types

- `SpineAtlas`, `SpineAtlasPage`, `SpineAtlasRegion`: parsed atlas descriptor
  and UV remapper.
- `SpineData`: Spine 4.2 intermediate representation produced by
  `parse_spine_json` and `parse_spine_skel`.
- `SpineConvertContext`, `SpineConvertedAssets`: conversion inputs and
  validated native Acacia stored payloads.
- `SpineImporter`: `acacia_asset::Importer` registered via `register`.

## Flow

1. `SpineImporter::analyze` validates settings, locates the companion `.atlas`
   file, and registers the `.atlas` and every page image as source inputs.
2. `SpineImporter::execute` parses the `.spine-json` or `.skel` source into
   `SpineData`, bakes each `.atlas` page into ATEX plus `Sprite` and
   `TextureAtlas` subassets, converts `SpineData` into native stored payloads,
   and writes `Skeleton2D` (primary), `Skin2D`, and `AnimationClip2D` outputs.

## Invariants and decisions

1. Claimed source extensions are `spine-json` and `skel` so generic `.json`
   files remain owned by `CopyImporter`.
2. `.spine-json` supports the full Spine 4.2 feature set. In `.skel` binary
   inputs, every section verified against Spine 4.2.22 `.json`/`.skel` export
   pairs is enabled: bones, slots, skins, events, IK constraints (`spineboy`,
   `raptor`, `hero`, `mix-and-match`, `stretchyman`, `tank`, `chibi-stickers`),
   transform constraints (`spineboy`, `alien`, `celestial-circus`, `owl`,
   `sack`, `snowglobe`, `stretchyman`, `tank`, `chibi-stickers`,
   `mix-and-match`), path constraints and path attachments (`hero`,
   `mix-and-match`, `stretchyman`, `tank`, `vine`) with path `position`
   timelines (`tank`), physics constraints (`celestial-circus`, `cloud-pot`,
   `sack`, `snowglobe`) with `inertia`/`strength`/`damping`/`mass`/`wind`
   (`sack`, `celestial-circus`) and `reset` (`cloud-pot`) timelines, region,
   mesh, bounding-box (`spineboy`), clipping (`coin`, `spineboy`, `tank`), and
   forward-referenced linked-mesh (`chibi-stickers`, `goblins`,
   `mix-and-match`) attachments, region sequences and `sequence` timelines
   (`dragon`), slot `attachment`/`rgba`/`rgba2` (`alien`, `coin`, `tank`), bone
   `rotate`/`translate`/`translatex`/`translatey`/`scale`/`shear` (`cloud-pot`,
   `sack`), deform, draw-order, and event timelines. Binary sections without a
   reference `.skel` (`point` attachments, mesh/linked-mesh sequences, physics
   constraint mix or non-wind global flags, slot `rgb`/`rgb2`/`alpha`, bone
   `scalex`/`scaley`/`shearx`/`sheary`/`inherit`, path `spacing`/`mix`, and
   physics `gravity`/`mix` timelines) return
   `SpineFormatError::UnverifiedBinaryFeature`.
3. Subasset fragments reject sanitized-name collisions (such as `a/b` and
   `a_b`) with an error naming both items rather than overwriting an output.
4. All angles convert from degrees to radians, including Bezier curve `cy1`
   and `cy2` handles on rotation and shear timelines.
5. Weighted mesh vertices sort `(SkinInfluence, bind_position)` pairs
   strongest-first in lockstep to match `SkinInfluences::new`.
6. Every converted payload validates through `acacia_animation2d::engine`
   (`skeleton_from_stored`, `skin_from_stored`, `clip_2d_from_stored`) before
   encoding with `acacia_binary::typed_payload::encode`.

## Dependencies

- `acacia-animation-core`, `acacia-animation2d` (`asset-data`),
  `acacia-asset` (`authoring`), `acacia-binary` (`typed-payload-encoding`),
  `acacia-core`, `acacia-import-core`, `acacia-import-support` (`sprite`,
  `texture`), `acacia-render2d` (`asset-data`), `acacia-value`, `glam`,
  `image`, `serde`, `serde_json`, `thiserror`.
- Dependent: `acacia-import`, behind its `acacia-import-spine` feature.

## Testing

- Unit tests in `src/tests/{atlas,json,skel,convert,importer}/` cover
  multi-page rotated atlases, Spine 4.2 JSON and `.skel` parsing, rejection of
  unknown JSON timelines and unverified `.skel` sections, linked-mesh and
  sequence trim/rotation conversion, fragment collision checks,
  `max_texture_size` downscaling, and end-to-end importer execution.
- Steps: `breadth.acacia-import-spine`.

## Entry points

- `register`: registers `SpineImporter` with an `ImporterRegistry`.
- `parse_spine_atlas`, `parse_spine_json`, `parse_spine_skel`,
  `convert_spine_data`.
