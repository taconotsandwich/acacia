# acacia-ui-style

The UI style engine: CSS parsing, the property registry, selector
matching, the cascade into `ComputedStyle`, and the units, conditions,
transitions and animations that depend on it.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Parses stylesheets, inline styles, selectors, `@media`, `@container`,
  `@keyframes` and `@font-face` into `Stylesheet` and its rules, with
  `CssDiagnostic`s for what it drops.
- Declares every longhand once in the property registry and reads
  parsing, inheritance, damage, interpolation and editor controls from
  that one row.
- Matches selectors against any tree through `DomAccess` and resolves
  each element's and pseudo-element's `ComputedStyle`.
- Resolves units, `calc()`, custom properties and `env()` values, and
  samples transitions and keyframe animations of computed styles.
- Publishes what it implements as an authoring fragment.

## Layout

| Module | Responsibility |
|---|---|
| `src/parser.rs`, `src/parser/` | stylesheet and value grammar, shorthands, at-rules |
| `src/property.rs`, `src/property/` | typed property values and `registry` (`UiPropertyDescriptor`, including `scroll-snap-stop` at 394, `scroll-padding-*`/`scroll-margin-*` in 550-569 and the CSS 2.1 §17 table longhands in 570-589) |
| `src/specified.rs` | `Declaration` (`set_custom_property_number`, `write_custom_property`), `SpecifiedValue`, `StyleDiagnostic`, `StyleRefusal` |
| `src/selector.rs`, `src/selector/` | `CanonicalSelector` (`reads_style_attribute`), authored pseudo-classes, compile and match |
| `src/cascade.rs`, `src/cascade/` | `StyleResolver`, `StyleContext`, structural matches, state reach |
| `src/computed.rs` | `ComputedStyle` |
| `src/style_rules.rs` | `StyleRules`: immutable rules, selector candidates, and structural/`[style]` candidate index |
| `src/media.rs`, `src/media/` | media and container conditions, `MediaEnvironment` |
| `src/units.rs`, `src/calc.rs`, `src/dimension.rs`, `src/env.rs` | lengths, math functions, angles and times, safe area |
| `src/custom.rs`, `src/custom_state.rs` | custom properties and `:state()` names |
| `src/animation.rs`, `src/animation/`, `src/keyframes.rs`, `src/transition.rs` | interpolation, timelines, keyframes, transitions |
| `src/transform.rs` | the canonical transform of a subtree and its origin |
| `src/important.rs`, `src/pseudo.rs`, `src/range_class.rs`, `src/font_face.rs` | `!important` queries, pointer states, text range classes, font faces |
| `src/authoring.rs` | `style_authoring_fragment` |

## Key types

- `Stylesheet` / `StyleRule`: parsed CSS; `StyleRules` adds selector
  candidates for matching.
- `UiPropertyDescriptor`: one longhand's identifier, name, grammar,
  initial value, inheritance, `UiDamage`, interpolation and editor
  control.
- `CanonicalSelector`: a compiled selector matched through `DomAccess`.
- `StyleResolver` with `StyleContext`: the cascade; `ComputedStyle` is
  its result.
- `Declaration`, `SpecifiedValue`, `SpecifiedOrigin`: what an authored
  rule or inline `style` attribute says before the cascade reads it;
  bound numeric inputs update custom properties in place on the element's
  inline declarations via `Declaration::set_custom_property_number`.

## Invariants and decisions

1. The registry is the only property table. Identifiers are explicit
   numbers in the reserved `UI_PROPERTY_BLOCKS` ranges, never declaration
   positions.
2. Shorthands have no identifier: they expand into longhands before the
   cascade. Logical inline inset shorthands (`inset-inline`,
   `inset-inline-start`, `inset-inline-end`) resolve `left` and `right`
   against the element's computed `direction` during the cascade.
3. The cascade follows CSS origin order (user-agent then author, reversed
   under `!important`) with bound custom properties flowing through the
   element's inline declarations.
4. The cascade picks a winner before reading any value: a losing
   declaration is never read, and one that refuses to read leaves its
   longhand inherited or initial, with a `StyleDiagnostic` from
   `resolve_with_diagnostics`.
5. A pseudo-element inherits only from its element and is reached only
   by authored rules (except `::-acacia-tooltip`, which layers author
   rules over user-agent tooltip defaults); a slot no rule names has no
   style at all. State pseudo-classes after a pseudo-element match against
   the part's own interaction state rather than the owner element's state.
   `::picker(select)` is the one pseudo-element that styles a real
   box: the cascade adds the rules a select matches with it to the
   picker node `DomAccess::select_picker_owner` names.
6. Pseudo-classes and pseudo-elements are closed sets: an unknown name
   is refused at the parse with a diagnostic, never left unmatched.
7. A `@container` query reads only sizes, and a query no container
   answers matches nothing. `condition_flip_readers` and
   `container_flip_readers` take a candidate node iterator so callers
   restrict invalidation scans to live nodes.
8. The authoring fragment's property, shorthand and keyword entries are
   generated from the registry, so the two cannot disagree. Keywords are
   filed once for the engine and keyed by spelling.
9. The content language (`ComputedStyle::language`) is no CSS property:
   the cascade reads it from the element's own `lang` attribute, and an
   element without one inherits it whole, like the root font size.
   `lang=""` marks it unknown. A change to it damages layout and paint.
10. `appearance` is `none` initially, as on the web; the UA sheet sets
    `auto` on the form controls and `acacia-split-view`. A winning
    `none` drops the replaceable UA control defaults from the cascade,
    so an author restyling a control starts from a bare box.
    `base-select` keeps everything `auto` keeps and lets a select's
    options show `::checkmark`; `base` renders controls from styleable
    pseudo-element parts.
11. `apply_changed` compares a row's field and writes it in place so
    unchanged or repeated declarations keep existing storage.
12. Replaced media elements (`img`, `video`, `svg`, `canvas`) default to
    `display: inline` in the UA stylesheet and stop `text-decoration`
    propagation as atomic inline-level boxes.
13. `cascade::blockify` applies CSS Display 3 §2.7 blockification at the
    end of element and `::before`/`::after` resolution for the document
    root, out-of-flow (`position: absolute | fixed`) boxes, floated boxes,
    and in-flow children of flex/grid containers (looking through
    `display: contents` ancestors via `DomAccess::computed_display`).
14. Tables follow the HTML UA sheet: `caption` is `table-caption`,
    `colgroup` and `col` are `table-column-group` and `table-column`,
    row groups centre vertically and rows and cells inherit
    `vertical-align`. `border-collapse`, `border-spacing`,
    `caption-side` and `empty-cells` inherit; `table-layout` does not.
    `visibility: collapse` hides like `hidden` everywhere outside table
    tracks.

## Dependencies

- `acacia-ui-api` (property, state and authoring ids), `acacia-api-desc`,
  `acacia-core`, `acacia-curve`, `acacia-value`.
- `cssparser` and `selectors` (with `precomputed-hash`) for the CSS
  grammar; `glam`, `serde`, `thiserror`, `uuid`, `bitflags`.
- Dependents: `acacia-ui`, `acacia-ui-core`, `acacia-ui-compiler`,
  `acacia-ui-layout`, `acacia-ui-text`, `acacia-ui-mount`,
  `acacia-ui-draw`, `acacia-ui-input`, `acacia-ui-script`,
  `acacia-ui-ffi`, `acacia-ui-editor`; also `acacia-editor-host`,
  `acacia-editor-app`, `acacia-graph-view-ui`, `acacia-tween`,
  `acacia-video`, `acacia-bindgen`, `acacia-dev-docs` and several
  editor crates.

## Features

- `test-support`: counts selector match attempts
  (`CanonicalSelector::take_match_attempts`); turned on by the
  `acacia-ui` and `acacia-ui-mount` dev-dependencies.

## Testing

- `src/tests/<module>/`: unit tests per module; `src/tests/lib/` covers
  the cascade end to end (selectors, container queries, custom
  properties, font-relative units, safe area, presentation states).
- Step: `breadth.acacia-ui-style`.

## Entry points

- `parse_stylesheet_with_diagnostics`, `parse_inline_style_with_diagnostics`
  and `rebase_css_urls`, called from `acacia-ui-core`'s CSS loader and
  `acacia-ui-compiler`.
- `StyleResolver::resolve_with_diagnostics`, called from
  `crates/acacia-ui-mount/src/systems/style.rs`.
- `style_authoring_fragment`, merged by `assemble_authoring_manifest`
  in `acacia-ui-compiler`.
