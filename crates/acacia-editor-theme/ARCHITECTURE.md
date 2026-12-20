# acacia-editor-theme

The editor's design tokens: the colors, lengths and font that every
editor panel and package editor draws with, as plain constants and as
CSS custom properties.

Package: none. Zone: tooling.

## Responsibilities

- Owns one borderless palette (`Rgba8` constants): stepped dark
  surfaces, text in three strengths, a blue accent with cyan, violet and
  gold, and status colors. Also the geometry of the editor widget system
  (radii, row, field, tab, toolbar and inspector heights, spacing and
  insets) and the UI font name (`UI_FONT`).
- Writes the same tokens as CSS custom properties (`THEME_CSS`), and the
  control defaults every package editor document starts from
  (`PACKAGE_BASE_CSS`). Owns the JetBrains Mono Medium, SemiBold, Bold and
  ExtraBold faces (`fonts/`, OFL 1.1) that the editor and launcher draw
  weights 500 to 800 with. A test keeps a generated `theme.css` (the four
  `@font-face` rules, then `THEME_CSS`) and a `fonts/` folder of copies of
  those faces in `assets/ui/` of both `acacia-editor-app` and
  `acacia-launcher-app` equal to their source
  (`UPDATE_EDITOR_THEME=1 cargo test -p acacia-editor-theme` rewrites them).
- Owns the viewport's tokens: the axis and canvas colors, the sizes and
  opacities of gizmos, guides, tools and grids in logical pixels, and
  `ViewportPalette`, the colors every viewport drawer takes.
- Holds no state and no dependencies, and no logic beyond color
  conversions, so any editor crate can take it without pulling in UI or
  engine code.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `Rgba8`, the token constants, the `COLOR_TOKENS`, `LENGTH_TOKENS` and `STRING_TOKENS` tables, the custom properties of `THEME_CSS`, and `PACKAGE_BASE_CSS` |
| `fonts/` | The Medium, SemiBold, Bold and ExtraBold faces of JetBrains Mono; the regular face stays embedded by `acacia-ui-text` |
| `src/widgets.css` | Standard CSS scrollbar defaults (`scrollbar-width`, `scrollbar-color`), canonical native checkbox styling (`input[type="checkbox"]`) and the widget classes (buttons, fields, rows, cards, chips, progress, toasts, graph and viewport pills, layout utilities), included at the end of `THEME_CSS` |
| `viewport` | `AXIS_X`, `AXIS_Y`, `AXIS_Z` and `CANVAS_BG`, their `VIEWPORT_COLOR_TOKENS` table and `VIEWPORT_THEME_CSS`; the gizmo, guide, tool, tween path and grid sizes and opacities; `ViewportPalette`; the `with_alpha`, `rgba_u8` and `rgba_f32` conversions |

## Key types

- `Rgba8`: an 8-bit RGBA color with a `const fn` constructor, so every
  palette entry is a `const`.
- `COLOR_TOKENS`, `LENGTH_TOKENS`, `STRING_TOKENS`: each token paired
  with its kebab-case style name (`panel-bg`, `tab-height`, `ui-font`).
- `THEME_CSS`: the custom properties (`--bg-panel`, `--accent`, `--r-md`
  and more) on `:root`, then `src/widgets.css`: standard scrollbar
  defaults (`scrollbar-width`, `scrollbar-color`) and the widget classes
  (`.btn`, `.field`,
  `.segmented`, `.subpanel`, `.prop-row`, `.chip`, `.toast`, ...) written
  against those properties. `PACKAGE_BASE_CSS` is `THEME_CSS` followed by
  borderless defaults for buttons, fields, selects and tables, and the
  domain sub-widget classes (`.channel-strip`, `.midi-keys`, `.tile-grid`,
  `.ui-stage`);
  `acacia-editor-build` puts it ahead of every package editor document.
- `ViewportPalette`: the axis, text, accent, status and canvas colors of
  the viewport, built by `ViewportPalette::from_theme` from the tokens.
  `guide` gives a camera, light, probe or canvas guide its color.

## Invariants and decisions

1. Hierarchy comes from stepped surface luminance rather than outlines:
   from the window through fields, panels and subpanels to raised
   controls, each surface is lighter than the one before.
2. No color token is fully transparent, and `PACKAGE_BASE_CSS` begins
   with `THEME_CSS`, so a package document has every custom property and
   widget class its defaults use. The widget classes and the scrollbar
   parts are defined once, here; documents do not define them again.
3. `TEXT_COLUMN` is derived from `CONTENT_INSET`, so section titles move
   with the shared leading inset.
4. Token style names are unique, start with a lowercase letter and use
   only lowercase letters, digits and single hyphens.
5. `--font-ui` and `--font-mono` both name JetBrains Mono, with no
   system-font fallback. The `@font-face` rules sit only in the generated
   `theme.css` files, whose `url()` resolves beside them; `THEME_CSS`
   and `PACKAGE_BASE_CSS` hold none, so a package document never names a
   font file it has no copy of.
6. `ViewportPalette` holds opaque tokens only. An opacity is applied
   where the color is drawn, from the viewport's alpha constants, so
   every drawer of one element agrees.

## Dependencies

- No workspace or external crates.
- Dependents: `acacia-editor`, `acacia-editor-host`, `acacia-editor-ui`,
  `acacia-editor-build`, `acacia-rendering-editor`,
  `acacia-rendering3d-editor`, `acacia-animation3d-editor`,
  `acacia-timeline-editor`, `acacia-tweening-editor`, `acacia-ui-editor`,
  `acacia-zone-editor`, `acacia-navigation-core-editor` (`world-view`),
  `acacia-audio-spatial-editor` (`world-view`) and
  `acacia-light2d-editor`.

## Testing

- `src/tests/lib/mod.rs` checks name uniqueness, the style-identifier
  rules, that the tables are non-empty, that `TEXT_COLUMN` derives from
  `CONTENT_INSET`, the surface ramp and the radii, that `THEME_CSS`
  carries the accent, that `PACKAGE_BASE_CSS` starts with it, that its
  tokens sit on `:root`, that no non-standard `-webkit-` names appear,
  that the widget classes and
  scrollbar parts are present, that every custom property the stylesheets
  read is defined, and that the generated `theme.css` and font copies in
  `acacia-editor-app` and `acacia-launcher-app` match their source.
- `src/tests/viewport/mod.rs` checks that every viewport color token is
  opaque and written into `VIEWPORT_THEME_CSS`, that `THEME_CSS` agrees
  with any viewport token it also declares, the palette's tokens, guide
  colors and the color conversions.
- Step: `breadth.acacia-editor-theme`.

## Entry points

- The public constants and tables; there is no registration.
