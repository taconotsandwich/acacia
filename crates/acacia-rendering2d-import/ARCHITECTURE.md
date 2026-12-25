# acacia-rendering2d-import

The 2D rendering package's importers: native `.ase` and `.aseprite` files,
`.spriteatlas` descriptors packed from loose images at import time, and
`.spritesheet` descriptors over sprite sheets packed elsewhere, each
producing a texture, its sprites and their atlas record.

Package: `acacia-rendering2d`. Zone: tooling.

## Responsibilities

- `AsepriteImporter` (`aseprite`, `.ase`, `.aseprite`): decodes Aseprite
  binary files (RGBA, grayscale and indexed modes, palettes, nested layer
  groups and blend modes, linked and zlib-compressed cels, embedded
  tilemaps, and 9-slice or pivot slices), composites one frame at a time
  to extract trimmed sprites, and packs them through `atlas_pack`.
- `SpriteAtlasImporter` (`sprite-atlas`, `.spriteatlas`): reads an
  `[atlas]` TOML table, resolves its source globs under the asset root,
  trims each image to its opaque pixels, and packs them through
  `atlas_pack`.
- `SpriteSheetImporter` (`sprite-sheet`, `.spritesheet`): reads a
  `[sheet]` TOML table naming an image and its TexturePacker (array or
  hash) or ShoeBox JSON beside the descriptor, and turns each frame into
  a sprite.
- All three emit the single-mip ATEX texture as the primary output and a
  `StoredSprite` per sprite plus a `StoredTextureAtlas` through
  `acacia-import-support`'s `emit_sprite_outputs`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` |
| `atlas_pack` | Shared alpha-bounds scan, rectangle crop, `crunch` power-of-two packing, ATEX bake and sprite subasset emission |
| `aseprite`, `aseprite::blend` | Binary `.ase`/`.aseprite` parser, whole-file bounded zlib decompression, layer visibility and clipped Porter-Duff/HSL compositing |
| `aseprite_importer` | `AsepriteImporter`, `AsepriteImportMode`, `AsepriteImportSettings`, single-canvas frame streaming and slice extraction |
| `sprite_atlas_importer` | `SpriteAtlasFile`, `AtlasSection`, `AtlasSource`; source resolution and trimming |
| `sprite_sheet_importer` | `SpriteSheetDescriptor`, `SheetFormat`; metadata parsing, frame rects |

## Key types

- `AsepriteImporter`: `Importer` in the `Source` stage, owned by
  `acacia-rendering2d`.
- `SpriteAtlasImporter` and `SpriteSheetImporter`: `Importer`
  implementations in the `Aggregate` stage, owned by the
  `acacia-rendering2d` package.
- `AtlasSection`: packing size and padding, trimming, compression,
  colour space, premultiplication, filter, wrap and pixels per unit,
  each optional.

## Invariants and decisions

1. Atlas sources must be normalized, asset-root-relative patterns: an
   absolute path, `.` or `..` is an error, never a fallback to the
   descriptor's folder. A pattern matching no file, or an atlas with no
   source, fails the import.
2. Unknown keys in `[atlas]` or Aseprite importer settings are errors,
   not silently ignored.
3. Sources resolve in sorted path order with duplicates dropped, and a
   sprite's id basis is its explicit id or file stem (a sheet frame's
   sanitized file name, an Aseprite frame's `frame_<i>` or
   `sanitize_slice_id_basis` slice name), so subasset ids hold across
   imports.
4. Every Aseprite slice key rectangle must have non-zero dimensions and
   lie inside the file's canvas (`0 <= x`, `0 <= y`,
   `x + width <= canvas_width`, `y + height <= canvas_height`); an
   out-of-canvas slice key fails the import rather than clamping.
5. A fully transparent loose atlas source is left out of the page; a
   fully transparent Aseprite frame keeps a 1x1 transparent placeholder
   so blank blink frames keep their subasset handles.
6. Aseprite parsing enforces one 64 MiB decoded-byte budget across all
   cels and embedded tilesets in the file (with bounded frame, layer,
   cel, tileset and slice counts), refuses truncated or oversized zlib
   streams, clips pixel and tilemap cels to the canvas before looping,
   caps total emitted sprites across slices and frames, and reuses one
   working frame canvas that is dropped before packing.
7. A sheet, an Aseprite file, and an atlas with `compression` `auto`
   take the import target's texture format; under BC7 a texture whose
   size is not block-aligned falls back to RGBA8.
8. `analyze` reports every resolved loose source image as an input, so a
   change to one reimports the atlas.

## Dependencies

- `acacia-render2d` (`asset-data`), `acacia-import-support` (`sprite`,
  `texture`), `acacia-import-core`, `acacia-asset` (`authoring`),
  `acacia-image`, `acacia-core`; `crunch`, `flate2`, `image`, `glob`,
  `toml`, `serde_json`.
- Dependent: `acacia-import`, which registers the importers for the
  `acacia-rendering2d` package.

## Testing

- `src/tests/`: Aseprite RGBA/indexed/tilemap/slice/blend decoding,
  out-of-canvas slice rejection, whole-file decode budget enforcement,
  single-canvas empty-frame streaming, off-canvas tilemap clipping,
  frame-count and emitted slice-by-frame sprite count caps, path
  rejection, unknown options, pixels per unit, packing without overlap,
  the RGBA8 fallback, linear premultiplied pages, and sheet format
  detection.
- Steps: `breadth.acacia-rendering2d-import`,
  `fast.sprite-atlas-option-rejection`.

## Entry points

- `register`, called from `crates/acacia-import/src/worker/builtins/packages.rs`
  when the project enables `acacia-rendering2d`.
