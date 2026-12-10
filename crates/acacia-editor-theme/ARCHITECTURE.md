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
  (`PACKAGE_BASE_CSS`).
- Owns the viewport's tokens: the axis and canvas colors, the sizes and
  opacities of gizmos, guides, tools and grids in logical pixels, and
  `ViewportPalette`, the colors every viewport drawer takes.
- Holds no state and no dependencies, and no logic beyond color
  conversions, so any editor crate can take it without pulling in UI or
  engine code.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `Rgba8`, the token constants, the `COLOR_TOKENS`, `LENGTH_TOKENS` and `STRING_TOKENS` tables, `THEME_CSS` and `PACKAGE_BASE_CSS` |
| `viewport` | `AXIS_X`, `AXIS_Y`, `AXIS_Z` and `CANVAS_BG`, their `VIEWPORT_COLOR_TOKENS` table and `VIEWPORT_THEME_CSS`; the gizmo, guide, tool and grid sizes and opacities; `ViewportPalette`; the `with_alpha`, `rgba_u8` and `rgba_f32` conversions |

## Key types

- `Rgba8`: an 8-bit RGBA color with a `const fn` constructor, so every
  palette entry is a `const`.
- `COLOR_TOKENS`, `LENGTH_TOKENS`, `STRING_TOKENS`: each token paired
  with its kebab-case style name (`panel-bg`, `tab-height`, `ui-font`).
- `THEME_CSS`: the custom properties (`--bg-panel`, `--accent`, `--r-md`
  and more) on `html, body`. `PACKAGE_BASE_CSS` is `THEME_CSS` followed
  by borderless defaults for buttons, fields, selects, tables and the
  `.subpanel`, `.inset-box` and `.chip` classes; `acacia-editor-build`
  puts it ahead of every package editor document.
- `ViewportPalette`: the axis, text, accent, status and canvas colors of
  the viewport, built by `ViewportPalette::from_theme` from the tokens.
  `guide` gives a camera, light, probe or canvas guide its color.

## Invariants and decisions

1. Hierarchy comes from stepped surface luminance rather than outlines:
   from the window through fields, panels and subpanels to raised
   controls, each surface is lighter than the one before.
2. No color token is fully transparent, and `PACKAGE_BASE_CSS` begins
   with `THEME_CSS`, so a package document has every custom property its
   defaults use.
3. `TEXT_COLUMN` is derived from `CONTENT_INSET`, so section titles move
   with the shared leading inset.
4. Token style names are unique, start with a lowercase letter and use
   only lowercase letters, digits and single hyphens.
5. `ViewportPalette` holds opaque tokens only. An opacity is applied
   where the color is drawn, from the viewport's alpha constants, so
   every drawer of one element agrees.

## Dependencies

- No workspace or external crates.
- Dependents: `acacia-editor` (re-exported as `acacia_editor::theme`),
  `acacia-editor-ui`, `acacia-editor-build`, `acacia-rendering-editor`,
  `acacia-animation3d-editor` and `acacia-timeline-editor`.

## Testing

- `src/tests/lib/mod.rs` checks name uniqueness, the style-identifier
  rules, that the tables are non-empty, that `TEXT_COLUMN` derives from
  `CONTENT_INSET`, the surface ramp and the radii, that `THEME_CSS`
  carries the accent, and that `PACKAGE_BASE_CSS` starts with it and
  names no unsupported selector such as `:root`.
- `src/tests/viewport/mod.rs` checks that every viewport color token is
  opaque and written into `VIEWPORT_THEME_CSS`, that `THEME_CSS` agrees
  with any viewport token it also declares, the palette's tokens, guide
  colors and the color conversions.
- Step: `breadth.acacia-editor-theme`.

## Entry points

- The public constants and tables; there is no registration.
