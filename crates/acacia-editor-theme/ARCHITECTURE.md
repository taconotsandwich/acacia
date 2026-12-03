# acacia-editor-theme

The editor's design tokens: the colors, lengths and font that every
editor panel and package editor draws with, as plain constants.

Package: none. Zone: tooling.

## Responsibilities

- Owns one high-contrast palette (`Rgba8` constants), the geometry of the
  editor widget system (radii, row, field, tab, toolbar and inspector
  heights, spacing and insets) and the UI font name (`UI_FONT`).
- Holds no logic, no state and no dependencies, so any editor crate can
  take it without pulling in UI or engine code.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `Rgba8`, the token constants, and the `COLOR_TOKENS`, `LENGTH_TOKENS` and `STRING_TOKENS` tables |

## Key types

- `Rgba8`: an 8-bit RGBA color with a `const fn` constructor, so every
  palette entry is a `const`.
- `COLOR_TOKENS`, `LENGTH_TOKENS`, `STRING_TOKENS`: each token paired
  with its kebab-case style name (`panel-bg`, `tab-height`, `ui-font`).

## Invariants and decisions

1. The palette is monochrome except `ERROR_TEXT` and `WARN_TEXT`, which
   carry severity: log and debugger rows pick them by level.
2. `SELECTION_BG_DIM` and `SOFT_BORDER` share a value but stay separate
   tokens because their roles differ.
3. `TEXT_COLUMN` is derived from `CONTENT_INSET`, so section titles move
   with the shared leading inset.
4. Token style names are unique, start with a lowercase letter and use
   only lowercase letters, digits and single hyphens.

## Dependencies

- No workspace or external crates.
- Dependents: `acacia-editor` (re-exported as `acacia_editor::theme`),
  `acacia-editor-ui`, `acacia-animation3d-editor` and
  `acacia-timeline-editor`.

## Testing

- `src/tests/lib/mod.rs` checks name uniqueness, the style-identifier
  rules, that the tables are non-empty and that `TEXT_COLUMN` derives
  from `CONTENT_INSET`.
- Step: `breadth.acacia-editor-theme`.

## Entry points

- The public constants and tables; there is no registration.
