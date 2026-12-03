# acacia-rendering2d-import

The 2D rendering package's importers: `.spriteatlas` descriptors, packed
from loose images at import time, and `.spritesheet` descriptors over
sprite sheets packed elsewhere, each producing a texture, its sprites
and their atlas record.

Package: `acacia-rendering2d`. Zone: tooling.

## Responsibilities

- `SpriteAtlasImporter` (`sprite-atlas`, `.spriteatlas`): reads an
  `[atlas]` TOML table, resolves its source globs under the asset root,
  trims each image to its opaque pixels, packs them into one
  power-of-two page with `crunch`, and bakes the page as a single-mip
  ATEX texture.
- `SpriteSheetImporter` (`sprite-sheet`, `.spritesheet`): reads a
  `[sheet]` TOML table naming an image and its TexturePacker (array or
  hash) or ShoeBox JSON beside the descriptor, and turns each frame into
  a sprite.
- Both emit the texture as the primary output and a `StoredSprite` per
  sprite plus a `StoredTextureAtlas` through `acacia-import-support`'s
  `emit_sprite_outputs`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` |
| `sprite_atlas_importer` | `SpriteAtlasFile`, `AtlasSection`, `AtlasSource`; source resolution, trimming, packing, texture format |
| `sprite_sheet_importer` | `SpriteSheetDescriptor`, `SheetFormat`; metadata parsing, frame rects |

## Key types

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
2. An unknown key in `[atlas]` is an error, not silently ignored.
3. Sources resolve in sorted path order with duplicates dropped, and a
   sprite's id basis is its explicit id or file stem (a sheet frame's
   sanitized file name), so subasset ids hold across imports.
4. A fully transparent atlas source is left out of the page.
5. A sheet, and an atlas with `compression` `auto`, take the import
   target's texture format; under BC7 a texture whose size is not
   block-aligned falls back to RGBA8.
6. `analyze` reports every resolved source image as an input, so a
   change to one reimports the atlas.

## Dependencies

- `acacia-render2d` (`asset-data`), `acacia-import-support` (`sprite`,
  `texture`), `acacia-import-core`, `acacia-asset` (`authoring`),
  `acacia-image`, `acacia-core`; `crunch`, `image`, `glob`, `toml`,
  `serde_json`.
- Dependent: `acacia-import`, which registers the importers for the
  `acacia-rendering2d` package.

## Testing

- `src/tests/`: path rejection, unknown options, pixels per unit,
  packing without overlap, the RGBA8 fallback, linear premultiplied
  pages, and sheet format detection.
- Steps: `breadth.acacia-rendering2d-import`,
  `fast.sprite-atlas-option-rejection`.

## Entry points

- `register`, called from `crates/acacia-import/src/worker/builtins/packages.rs`
  when the project enables `acacia-rendering2d`.
