# acacia-import-support

Shared building blocks for importers: the ATEX texture bake, sprite
slicing and sprite output, and the image import settings that several
domain importers read.

Package: none. Zone: tooling.

## Responsibilities

- Owns the one path that turns decoded RGBA8 pixels into an ATEX
  texture, so standalone image importers and embedded model textures
  produce identical bytes.
- Owns sprite slicing and the writing of `StoredSprite` and
  `StoredTextureAtlas` cache files shared by the 2D importers.
- Owns the serde shapes of the sprite and terrain sections of image
  import settings, and terrain settings validation.
- Registers no importer and reads no source files; callers decode
  images and hand over pixels and settings. The crate forbids `unsafe`.

## Layout

| Module | Responsibility |
|---|---|
| `compression` (`texture`) | `bake_atex_texture`, `AtexBakeOptions`, `TextureBakeError`, `compress_mip` through `imgio`, sRGB and linear conversion, premultiplication, resampling, `baked_extent`, `storable_texture_format`, `resolve_texture_format`, `target_texture_format`, the `FORMAT_*` ids |
| `sprite_slicing` (`sprite`) | `slice_sprites`, `SpriteSliceError` for each `SpriteMode`; `SpriteEmission` and the polygon `EmittedMesh` triangulated with `earcutr` |
| `sprite_emit` (`sprite`) | `emit_sprite_outputs` and `emit_sprite_outputs_with_prefix`, `encode_stored`, `cache_path_for_subasset`, `sprite_fragment`, `StoredSpriteCommon` |
| `sprite_settings` | `SpriteSettings`, `TextureSettings`, `TextureCompression` and the slicing setting records |
| `terrain_settings` | `TerrainImageSettings`, `validate_terrain_image_settings`, `MAX_RESOLUTION`, `MAX_GRID_AXIS` |

## Key types

- `AtexBakeOptions`: size cap, mips, target format, premultiplication
  and input color space for one bake; `BakedTexture` returns the ATEX
  bytes and the size-clamped pixels that sprite slicing works on.
- `SpriteEmission`: one slice; its `id_basis` (an authored `id` before
  a name) is what the subasset id hashes, so renaming a pinned frame
  keeps its handle.
- `TextureSettings` and `SpriteSettings`: the settings records, with
  unknown fields refused.

## Flow

A bake clamps the longest edge to `max_size`, builds a linear-space mip
chain (sRGB input is linearized and re-encoded), premultiplies when
asked, compresses each mip and writes the ATEX header and mips. Sprite
importers then slice the clamped pixels with `slice_sprites` and write
one sprite per emission plus the atlas with `emit_sprite_outputs`.

## Invariants and decisions

1. A block format (BC7, ASTC 4x4, ETC2) applies only when the base
   extent after clamping is whole blocks; any other extent is stored as
   RGBA8. Images are never resized to fit blocks, since that would move
   authored sprite coordinates.
2. Straight-alpha pixels resample weighted by alpha, so mips and
   downscales keep the color of covered texels without halos.
3. Every bake writes the `ATEX_VERSION` container from `acacia-image`.
4. Compression runs one mip at a time on a named worker thread, behind
   a process-wide lock. BC7 and ETC2 are encoded as linear texels for
   either color space, since their blocks decode alike in both. An
   opaque texel can decode one level short of opaque in BC7.
5. Sprite records are encoded with `encode_stored`, so every importer
   writes byte-identical cache files; atlas fragments must end in
   `.acaciadata`.
6. `MAX_RESOLUTION` and `MAX_GRID_AXIS` copy the terrain runtime limits
   because every image import carries terrain settings, even without a
   terrain package; the terrain importer's tests check the two agree.

## Dependencies

- `acacia-asset` for the import request and output types,
  `acacia-core` for texture enums; `acacia-image` and `imgio` with
  `texture`; `acacia-render2d` (`asset-data`), `acacia-binary` and
  `earcutr` with `sprite`.
- Dependents: `acacia-import-core` (`model-textures`),
  `acacia-rendering-import`, `acacia-rendering2d-import`,
  `acacia-tilemap2d-import`, `acacia-animation2d-import`,
  `acacia-terrain3d-import`,
  `acacia-ui-shader-aot`.

## Features

- `texture`: the `compression` module and its encoders.
- `sprite`: the `sprite_slicing` and `sprite_emit` modules and the 2D
  render data they write.
- Neither is on by default; each dependent turns on what it uses.

## Testing

- `src/tests/` covers each slicing mode, sprite emission, the GPU
  formats per target, how closely each block format's decoded texels
  match the source, alpha handling across mips and downscales, block
  alignment, and terrain settings limits.
- Steps: `breadth.acacia-import-support.base`,
  `breadth.acacia-import-support.sprite-texture`.

## Entry points

None.
