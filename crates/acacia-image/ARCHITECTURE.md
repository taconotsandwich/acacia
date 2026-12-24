# acacia-image

The CPU-side texture asset: the baked ATEX container, loose source images
decoded through the `image` crate, and the loader that registers both with
the asset server.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `Texture` (asset type `acacia.image.texture`): extent,
  `ImageFormat`, base mip data and further `ImageMip` levels. GPU upload
  belongs to the render crates. It implements the core
  `engine::TextureAssetType` seal as the `Asset` kind, so an
  `AssetRef<Texture>` converts to a `TextureRef`.
- Owns `ImageFormat` (`Rgba8`, `Bc7`, `Astc4x4`, `Etc2`), its numeric ids
  and the block math that turns a mip extent into a byte count.
- Owns the ATEX reader (`ATEX_MAGIC`, `ATEX_VERSION`), which
  `acacia-import-support` re-exports for its writer.
- Owns `ImageLoader` and `ImagePlugin`, and `decode_image` for bytes a
  script downloaded or built.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `Texture`, `ImageMip`, `ImageMipView`, the ATEX constants and reader, `ImageLoader`, `ImagePlugin` |
| `engine` | Cross-crate CPU buffer, format, mip, and completeness helpers for `Texture` |
| `pixel_format` | `ImageFormat`: `stable_id`, `from_stable_id`, block sizes, `data_len_for_extent`, `physical_extent` |
| `decode` | `decode_image`, `ImageDecodeError`; the RGBA8 conversion of a decoded source image |
| `src/script.rs` | Explicit opt-in script API re-export (`Texture`) |

## Key types

- `Texture`: private fields behind script-facing `width`, `height`, and
  `mip_level_count` accessors; CPU-side construction, format, pixel data,
  `mip_extent`, `mip_level`, and `is_data_complete` live in `engine`.
- `ImageLoader`: an `AssetLoader` for `acaciadata`, `png`, `jpg`, `jpeg`,
  `bmp`, `tga` and `gif`.
- `ImageDecodeError`: `NoCodecs` when the bytes are not ATEX and the
  build has no codecs; `Invalid` otherwise.

## Flow

`ImagePlugin` registers `ImageLoader` on the `AssetServer`. A load first
checks the content: bytes that start with the ATEX magic decode as ATEX
whatever the catalog key names them, because an imported texture keeps
its source file name as its key. Otherwise the extension picks the
decoder, and a loose source image is converted to RGBA8. `decode_image`
has no name to go by, so it checks the ATEX magic and then lets the codecs
sniff the format; TGA has no signature, so it is not recognised there.

## Invariants and decisions

1. The ATEX reader refuses a short header, another version, zero
   dimensions, no mips, an unknown format id, a mip whose length differs
   from its extent's byte count, and trailing bytes.
2. Each mip halves the previous extent, never below 1.
3. `decode_image` hands out only RGBA8 ATEX textures; a block-compressed
   one has no pixels to return.
4. Without `codecs`, a loose image is a content error that names the
   asset, and ATEX still decodes.
5. No `unsafe` code (`forbid(unsafe_code)`).

## Dependencies

- Workspace: `acacia-core`, `acacia-app`, and `acacia-loader` without
  default features. External: `serde`, `thiserror`, and `image` with
  `codecs`.
- Dependents: the render, UI, terrain, tilemap, material, environment and
  VFX crates, the import crates, `acacia-world-hydrate`,
  `acacia-editor-host`, `acacia-runtime` and the `acacia` facade.

## Features

- `codecs` (default): loose image decoding through `image`. Runtime
  edges turn default features off; `acacia-runtime` forwards its
  `runtime-codecs` feature here. In both dev and release, `acacia-build`
  selects it according to the project's `runtime_codecs` switch.

## Testing

- `src/tests/lib/mod.rs`: ATEX headers and their errors, mip extents
  and validation, format ids and block layout, extension dispatch over
  every registered source extension and the ATEX-first rule;
  `src/tests/lib/integration.rs` loads a PNG through an `AssetServer`
  with `codecs`.
- `src/tests/decode/mod.rs`: `decode_image` over ATEX and source bytes.
- `breadth.acacia-image`.

## Entry points

- `ImagePlugin`, `ImageLoader`, `decode_image`, and `engine::texture_*` helpers.
- `script`: opt-in script surface re-exporting `Texture`.
