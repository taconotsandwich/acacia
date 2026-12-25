# acacia-text

Text engine for rendering and UI: the font database and the `Font` asset,
pure text style value types, text preparation and shaping into lines of
glyphs, the glyph atlas they paint from, and the caret, selection and
editing model of text fields.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Owns `FontSystem` (a `cosmic-text` font database with `fontdb::Database::query` matching, a secondary alias database for `@font-face`, family fallback and slant selection) and the `Font` asset with its `FontLoader`.
- Owns text preparation (`white-space` collapsing, `text-transform`
  cased in each fragment's content language) with a byte mapping back
  to the authored source, and shaping through
  `cosmic-text`: line breaking, bidi, spacing, alignment, indent,
  ellipsis, decorations and range classes.
- Owns `GlyphAtlas`: one single-channel texture of rasterized glyph
  masks, filled with `swash`, packed with `ShelfPacker`.
- Owns edit geometry (hit tests, carets, selection rectangles) and the
  text field reducer with undo history, IME composition and clipboard.
- Holds no GPU code and no UI tree. `acacia-ui-paint` uploads the atlas;
  `acacia-ui-mount` and `acacia-ui-draw` place shaped text in boxes.
- The crate forbids `unsafe` code.

## Layout

| Module | Responsibility |
|---|---|
| `style` | Text style enums (`TextAlign`, `UnicodeBidi`, `WhiteSpace`, `OverflowWrap`, `WordBreak`, `TextDecorationLine`, `TextDecorationThickness`, `TextDecorationStyle`, `Direction`, `TextTransform`, `FontStyle`) and `RangeClass` |
| `font_system`, `font_asset`, `engine` | `FontSystem` (with monotonic `revision`); `Font`, the `acacia.text.font` asset, `FontLoader`, and engine-only `FontState`/`font_from_bytes`/`font_text_attributes` |
| `font_metrics` | `FontUnitMetrics`, `FontMetrics` trait, and `FontMetricsSource`, the `ch`, `ex`, ascent, descent and line gap of a `FontSystem` snapshot |
| `preparation`, `prepared_text`, `transform` | `prepare_inline_fragments` over `InlineFragment`s; `PreparedText` and its `PreparedRun` source mapping; `text-transform` casing |
| `shaper`, `shaper_flow`, `source_spans` | `TextShaper` (`shape`, `shape_rich`, `shape_rich_styled`), `TextAttributes`, `ShapingSpan`, `RichSpan` and the bidi level it resolved to over a paragraph wider than the text shaped (`bidi_level`): once any span of a call has one, every span is written at exactly its level, the base mark opening each paragraph and one override per level raised and one pop per level dropped only where the level changes, so spans at one level still shape as one run, their own `direction` and `unicode-bidi` unread and a level below the base's laid out at the base; family runs and indent; buffer offsets back to each prepared text |
| `line_break`, `direction`, `ellipsis` | `BreakPolicy` and `LineBreaks`; bidi wrapping and marks, `first_strong_direction` (`unicode-bidi`), the `unicode-bidi` controls (`bidi_controls`) and spans written at given levels; `LineOverflow` (uses `cosmic-text` `Ellipsize::End` for single-line single-span unemboldened text and `Elision` otherwise) |
| `decoration`, `text_ranges`, `synthesis` | `DecorationRun` placed from `cosmic-text` `DecorationSpan` metrics during shaping and font metrics for re-sliced lines; `ClassedRange`; synthetic bold strength |
| `shaped_text` | `ShapedText`, `ShapedLine`, `ShapedGlyph`, `GlyphQuad`, `centered_origin_pixels`, and the raster keys a glyph paints under |
| `atlas`, `shelf_packer` | `GlyphAtlas` (with monotonic `data_revision`), `GlyphKey`, `GlyphRasterMode`, `AtlasRegion`, `GlyphFallback`, `populate_glyph_atlas`, `refresh_glyph_uvs`, `glyph_atlas_frame_end_system`; SDF glyphs (`src/atlas/sdf.rs`) and outline emboldening (`src/atlas/embolden.rs`) |
| `edit` | `TextHit`, `CaretRect`, `TextAffinity`; `hit_test`, `caret_rect`, `selection_rects` on `ShapedText` |
| `editing` | `apply_text_edit`, `TextFieldState`, `TextEditHistory`, `TextSelection`, `TextComposition`, clipboard, input filters, masking and word steps |
| `error` | `TextError` |

## Key types

- `PreparedText`: the shaped string and the authored string it came from, joined by `PreparedRun`s. Everything that
  reports a position to authoring (caret, selection, inline fragment bounds, missing-glyph diagnostics) maps through
  it.
- `ShapedText`: lines of glyphs in logical pixels, each with its fonts' ascent and descent. A `ShapedGlyph` carries
  its source bytes, bidi level, layout position and, once placed, its fill and stroke quads.
- `GlyphKey`: the identity of one atlas bitmap: glyph, face, physical raster size, weight, rasterizer flags, stroke
  width and `GlyphRasterMode` (`Smooth`, `Sdf`, `Pixel`).
- `TextFieldState`: one field's selection, composition and history. It never holds the value; `apply` takes the
  current value and reports the next one, so a mounted DOM node, an inspector row and a test share it.
- `FontMetricsSource`: a snapshot of a `FontSystem`'s faces, from `FontSystem::metrics_source`, that measures `ch`,
  `ex` and the vertical metrics line layout reads without borrowing the system. Clones share the snapshot and its
  measurements.

## Flow

1. An inline formatting context calls `prepare_inline_fragments`, which
   collapses white space across fragments and applies `text-transform`.
2. `TextShaper` resolves the family chain and slant through
   `FontSystem`, applies break, bidi and spacing rules, and lays the text
   out in a `cosmic-text` buffer at a maximum width. The result is a
   `ShapedText` with decorations placed for every run, cut with an
   ellipsis when `LineOverflow` asks for one.
3. To paint, each glyph yields `raster_keys` at the window's scale;
   `GlyphAtlas::get_or_insert` rasterizes and packs the bitmap once per
   key. `acacia-ui-paint` uploads the atlas when `is_dirty` reports it. A full atlas turns a glyph away until `glyph_atlas_frame_end_system` empties it at the frame end; every consumer then places its glyphs again on the `placement_revision` change.
4. A text field hit-tests the `ShapedText` for a caret, and feeds keys,
   committed text, composition and clipboard operations to
   `TextFieldState::apply`.

## Invariants and decisions

1. Shaping works in logical pixels; only rasterization multiplies by the
   target scale. `GlyphKey` holds the physical size, so a 2x window
   rasterizes its own bitmaps instead of upscaling 1x ones.
2. Weight, slant flags and stroke width are in `GlyphKey` because each
   changes the bitmap one face draws; without them upright and synthesized
   slanted or bold text would share an entry.
3. A family with no face in the requested slant is set in the substitute
   `select_style` picks, never in whichever face the database lists
   first, so a document sets in the same faces on every machine. A
   slanted request no face answers is synthesized from the upright face.
4. Letter and word spacing go into shaped advances before lines break,
   so they move the breaks and the reported width, and zero spacing
   shapes exactly as unspaced text.
5. Decorations are placed from the face's own underline, strikeout and
   ascender metrics on every line, so drawing a rule never reshapes text.
6. Undo grouping depends only on the edits, never on a clock: the same
   keystrokes give the same history, at most `TEXT_UNDO_DEPTH`
   transactions. IME preedit never reaches the value or the history.
7. The atlas starts at 1024 square texels and doubles up to 4096,
   repacking every glyph and bumping `placement_revision`. Each glyph
   keeps a transparent border so linear sampling stays exact across
   growth. A glyph that fails to rasterize draws the font's missing glyph (`GlyphFallback`), and a failed key is remembered.
   A glyph larger than 4096 is refused for good; one a full 4096 atlas has no room for is refused only until the frame ends, when the atlas empties at its size and bumps `placement_revision`. No region moves inside a frame but by growth, so a consumer placed earlier in the frame draws true, and text placed again after an empty needs no growth. When the frame right after an empty fills it again, the text on screen alone fills it: the atlas keeps its glyphs, warns once, and empties again only after a frame turns none away.
8. Missing glyphs and styles are warned about once per key, with a cap,
   and not while fonts are still loading (`set_pending_fonts`).
9. An `InlineFragment`'s language tailors only the case mapping where a
   language changes Unicode's default: Turkish and Azerbaijani keep `i`
   and its dot apart in both cases. It is read at preparation; the
   `cosmic-text` buffer takes no per-run language, so it does not reach
   OpenType language systems or font fallback.
10. `ch` and `ex` measure the face shaping would pick for a family list
    (its first family a face answers, else the sans-serif) at the
    requested weight and slant; a face with no `0` or x-height leaves the
    cascade's half em. Ascent, descent and line gap are the typographic
    ones when the face asks for them (`USE_TYPO_METRICS`), else `hhea`'s. A `FontMetricsSource` keeps its snapshot until the
    face count changes, so readers restyle only when fonts are added.
11. A line height of zero shapes lines of zero height. `TextShaper` keeps
    its own metrics and gives each line its span's line height or that
    default; the `cosmic-text` buffer refuses a zero line height and reads
    none of its own, so it is built with a placeholder in that case.

## Dependencies

- `acacia-core`, `acacia-ecs` (`Resource`), `acacia-loader` (`FontLoader`); external
  `cosmic-text`, `swash`, `unicode-bidi`, `unicode-segmentation`, `unicode-linebreak`,
  `hashbrown`, `serde`.
- Dependents: `acacia-render` (inserts `FontSystem` and `GlyphAtlas` as resources and registers `FontLoader`; it or `acacia-ui`, whichever inserts the atlas, registers `glyph_atlas_frame_end_system`),
  `acacia-rendering-import` (validates fonts with `engine::font_from_bytes`), `acacia-ui-style`, `acacia-ui-core`,
  `acacia-ui-layout`, `acacia-ui`, `acacia-ui-paint`, `acacia-ui-mount`, `acacia-ui-draw`, `acacia-ui-input`,
  `acacia-ui-editor`; tests of `acacia-ui-shader-aot`.

## Features

- `embedded-font` (default): embeds `fonts/JetBrainsMono-Regular.ttf`
  and makes it every generic family. Without it `FontSystem::new` starts
  empty and nothing renders until a font is registered.
  `acacia-rendering-import`, `acacia-ui-style`, `acacia-ui-core`, `acacia-ui-layout`
  and `acacia-ui-editor` turn it off.

## Testing

- Unit tests in `src/tests/`, one directory per module. Most shaping,
  atlas and font tests need `embedded-font`; `src/tests/fixtures/font-face`
  holds the Noto Serif faces for `@font-face`, slant, fallback, metrics and
  embolden tests. `benches/text_hot_paths.rs` counts shaping and placement.
- `examples/glyph_digest.rs`, run by `just inspect glyph-digest`, prints
  a digest of every atlas mask to compare font crate versions. No step
  runs it; `crates/acacia-dev-catalog/src/step_catalog/deferred_targets.tsv`
  records why.
- Step: `breadth.acacia-text`. Text pixels are checked in
  `acacia-ui-shader-aot` by `gpu.ui-pixels`.

## Entry points

- `FontLoader`, registered with the asset server by `acacia-render`; `script` re-exports `Font` and `GlyphRasterMode`.
