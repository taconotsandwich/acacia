# acacia-rendering-import

The importers of the rendering package: source images become ATEX
textures (and, with 2D rendering, sprite subassets), WGSL files
become shader assets, AngelCode `.fnt` bitmap fonts compile into SFNT
`Font` assets, and `ttf`/`otf` fonts register copy-importer extensions.

Package: `acacia-rendering`. Zone: tooling.

## Responsibilities

- Owns `ImageImporter` (`image`: png, jpg, jpeg, tga, bmp, hdr, exr,
  webp, tif, tiff), `ShaderImporter` (`shader`: wgsl) and
  `BmfontImporter` (`bmfont`: fnt), all at `ImportStage::Source`.
- Owns the image settings schema and its validation: `asset_kind`
  (`texture`, `sprite` or `terrain`) and the `texture`, `sprite` and
  `terrain` tables.
- Leaves texture baking, sprite slicing and sprite emission to
  `acacia-import-support`, and terrain images to an injected
  `TerrainImageImporter`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, `register_with_terrain`, `register_copy_importer_extensions` (`ttf`, `otf` validated with `acacia_text::engine::font_from_bytes` as `acacia.text.font`), and `register_ui_authoring` |
| `image_importer` | `ImageImporter`, `TerrainImageImporter`, `IMAGE_IMPORTER_ALGORITHM`; bakes the ATEX texture and, for sprites, the slices |
| `image_import_settings` | `ImageImportSettings` and `ImageAssetKind`; schema, decode and the range checks the schema cannot express |
| `shader_importer` | `ShaderImporter`: writes the WGSL text as a `Shader` payload |
| `bmfont`, `bmfont::sfnt`, `bmfont_importer` | `BmfontImporter` (`BMFONT_IMPORTER_ALGORITHM`): bounded Text, `quick-xml` XML and Binary v3 `.fnt` parser and single-page-streaming TrueType SFNT compiler |

## Key types

- `ImageImporter`: one importer for every image kind. It optionally
  holds a boxed `TerrainImageImporter`; a `terrain` image without one
  fails with an error naming `acacia-terrain3d`.
- `TerrainImageImporter`: the `analyze` and `execute` hooks
  `acacia-terrain3d-import` implements (`terrain_image_importer`).

## Flow

`decode_image_import_settings` validates the settings against the
schema, decodes them with `acacia-binary` and runs
`validate_runtime_settings`. `execute` then hands `terrain` to the
terrain hook; otherwise it decodes the source, clamps it to the smaller
of the target's and the setting's max size, picks a storable format for
the target, bakes it with `bake_atex_texture` and writes the primary
`Texture` output. A `sprite` also runs `slice_sprites` and
`emit_sprite_outputs`, resolving `sibling_normal` to an asset id.

## Invariants and decisions

1. Only a sprite premultiplies alpha. Textures feed UI images,
   materials and billboards that blend straight, so they keep their
   pixels.
2. Settings are strict: unknown fields are rejected
   (`deny_unknown_fields`), and non-finite floats, empty or oversized
   frames and out-of-range grid integers are errors, never clamped.
3. Without the `acacia-rendering2d` feature a `sprite` image is an
   error naming that package, not a plain texture.
4. The terrain importer is injected through `register_with_terrain`
   because `acacia-terrain3d-import` depends on this crate; naming it
   here would be a cycle.
5. The shader importer only rejects empty files. The cached source is
   a build input: `acacia build` composes it into the shader library.
6. `BmfontImporter` confines the `.fnt` source and every relative page
   file to regular files inside the canonical asset root through
   `acacia_import_core::canonical_source_input`, reports every page in
   `analyze`'s source inputs, bounds `.fnt` and page sizes, counts,
   glyph scan area and header-probed page RGBA bytes (streaming one
   page at a time), emits multi-subtable format 0 `kern` tables rather
   than dropping pairs above 10,920, rejects conflicting repeated
   kerning records for the same pair naming the pair, fails on any
   metric, coordinate, advance, kerning or contour delta that overflows
   TrueType 16-bit font units, and validates the compiled SFNT bytes
   with `acacia_text::engine::font_from_bytes`. A glyph with `chnl` 1, 2, 4
   or 8 samples blue, green, red or alpha; any other `chnl` (such as 15)
   takes alpha when below 255 and otherwise the brightest RGB channel,
   so opaque black is empty background.

## Dependencies

- `acacia-asset` and `acacia-binary` (with `authoring`),
  `acacia-import-core`, `acacia-import-support` (`texture`),
  `acacia-image`, `acacia-shader`, `acacia-text` (`Font`),
  `acacia-core`; `image` decodes images and `quick-xml` parses XML
  `.fnt` descriptors.
- Dependents: `acacia-import` (the import worker) and
  `acacia-terrain3d-import`.

## Features

- `acacia-rendering2d`: sprite import, through
  `acacia-import-support/sprite`; `acacia-import`'s `acacia-rendering2d`
  feature turns it on.
- `ui`: `register_ui_authoring`, which adds the `<acacia-vfx>` fragment
  of `acacia-vfx` to `acacia-ui-authoring`; `acacia-import`'s
  `acacia-ui` turns it on.
- `model-textures`: forwards `acacia-import-core/model-textures`; here
  it only compiles the `atex_parity` tests.

## Testing

- Unit tests in `src/tests/`, one folder per module, over the request
  builders of `acacia-import-test-support`. `atex_parity` checks that a
  texture embedded in a model encodes like the same image imported on
  its own; `bmfont_importer` covers Text, XML (including numeric
  character references) and Binary v3 `.fnt` compilation, multi-subtable
  kerning, channel coverage, symlink/directory confinement, and font-unit
  overflow rejection.
- Step: `breadth.acacia-rendering-import`.

## Entry points

- `register`, `register_with_terrain` and `register_copy_importer_extensions`, called by `acacia-import`
  when the rendering package is enabled; `register_ui_authoring` when
  UI and a particles package are.
