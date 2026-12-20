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
| `src/parser.rs`, `src/parser/` | stylesheet and value grammar, shorthands, at-rules; `parse_wide_color` (`parser/color.rs`): a `WideColor`, unclamped linear sRGB in `f64`, so a `display-p3` colour read back from its serialization lands where it was |
| `src/property.rs`, `src/property/` | typed property values and `registry` (`UIPropertyDescriptor`, including `scroll-snap-stop` at 394, `scroll-padding-*`/`scroll-margin-*` in 550-569 (animating as lengths) and the CSS 2.1 §17 table longhands in 570-589) |
| `src/specified.rs` | `Declaration` (`set_custom_property_number`, `write_custom_property`), `SpecifiedValue`, `StyleDiagnostic`, `StyleRefusal` |
| `src/selector.rs`, `src/selector/` | `CanonicalSelector` wrapping `selectors::parser::Selector` (`reads_style_attribute`, `SelectorVisitor` scans), `selectors::Element` matching over `DomAccess` (`matching.rs`, `NodeTokens` for `OpaqueElement`), `StateReach`, authored pseudo-classes (`:link`, `:any-link` match `a`/`area` with `href`), `:dir()` (`direction.rs`) and `:lang()` (`language.rs`) |
| `src/cascade.rs`, `src/cascade/` | `StyleResolver`, `StyleContext`, structural matches, state reach, the user-agent stylesheets (`user_agent.rs`: HTML's own rules; `engine_elements.css`: the rules of the engine's own elements, applied after them at the same origin, the file a browser check loads verbatim); `resolve_owned_box` for a box the runtime styles as a pseudo-element, and `resolve_picker_part` for what `::-acacia-picker` holds, which no author rule reaches |
| `src/computed.rs` | `ComputedStyle` |
| `src/style_rules.rs` | `StyleRules`: immutable rules, selector candidates, attribute reads and relational candidate index |
| `src/media.rs`, `src/media/` | media and container conditions, `MediaEnvironment` |
| `src/units.rs`, `src/calc.rs`, `src/dimension.rs`, `src/env.rs` | element-dependent lengths and the `FontMetrics` they measure fonts through, math functions, angles and times, safe area |
| `src/custom.rs`, `src/custom_state.rs` | custom properties and `:state()` names |
| `src/animation.rs`, `src/animation/`, `src/keyframes.rs`, `src/transition.rs` | interpolation, timelines, keyframes, transitions |
| `src/transform.rs` | the canonical transform of a subtree and its origin |
| `src/important.rs`, `src/pseudo.rs`, `src/range_class.rs`, `src/font_face.rs` | `!important` queries, pointer states, text range classes, font faces |
| `src/authoring.rs` | `style_authoring_fragment` |

## Key types

- `Stylesheet` / `StyleRule`: parsed CSS; `StyleRules` adds selector
  candidates for matching.
- `UIPropertyDescriptor`: one longhand's identifier, name, grammar,
  initial value, inheritance, `UIDamage`, interpolation and editor
  control.
- `CanonicalSelector`: a compiled selector wrapping `selectors::parser::Selector<AcaciaSelector>`, matched through `DomAccess`.
- `StyleResolver` with `StyleContext`: the cascade into `ComputedStyle`,
  with the media environment, query containers and `units::FontMetrics`
  (`ch`, `ex`, and the ascent, descent and line gap line layout reads).
- `Declaration`, `SpecifiedValue`, `SpecifiedOrigin`: a rule's or inline
  `style`'s value before the cascade (`set_custom_property_number`).

## Invariants and decisions

1. The registry is the only property table. Identifiers are explicit
   numbers in the reserved `UI_PROPERTY_BLOCKS` ranges, never declaration
   positions.
2. Shorthands have no identifier: they expand into longhands before the
   cascade. `inset-inline`, `inset-inline-start` and `inset-inline-end`
   resolve `left` and `right` by the element's computed `direction`.
3. The cascade follows CSS origin order (user-agent then author, reversed
   under `!important`) with bound custom properties flowing through the
   element's inline declarations. The UA sheet hides a non-`:open` `dialog`,
   a non-`:popover-open` `[popover]`, a closed owned box; author `display` shows.
4. The cascade picks a winner before reading any value: a losing declaration
   is never read, and one that refuses to read leaves its longhand inherited
   or initial, with a `StyleDiagnostic` from `resolve_with_diagnostics`.
5. A pseudo-element inherits only from its element and is reached only
   by authored rules (`::-acacia-tooltip`, `::-acacia-picker` and
   `::file-selector-button` over UA defaults); a slot no rule names has
   no style. User action pseudo-classes, and `:is()`, `:not()` and
   `:where()` of them, after any pseudo-element match the part's state. Every pseudo-class may
   follow `::picker(select)` and `::details-content`, but tree-structural
   ones never match there; a second pseudo-element is refused.
   `::picker(select)` alone styles a real box: its prefix matches the
   owner `DomAccess::select_picker_owner` names, its suffix the picker.
6. Pseudo-classes and pseudo-elements are closed sets: an unknown name
   is refused at the parse with a diagnostic, never left unmatched.
7. A `@container` query reads only sizes, and a query no container
   answers matches nothing. `condition_flip_readers` and
   `container_flip_readers` take candidate nodes, so scans skip dead ones.
8. The authoring fragment's property, shorthand and keyword entries are
   generated from the registry, so the two cannot disagree. Keywords are
   filed once for the engine and keyed by spelling.
9. The content language (`ComputedStyle::language`) is no CSS property:
   the nearest `lang` states it (`lang=""`: unknown), inherited whole like
   the root font size; a change damages layout and paint. `:lang()` reads
   it by RFC 4647 extended filtering. `:dir()` matches HTML's directionality
   (`DomAccess::auto_directionality` for `dir=auto` and `bdi` text); the UA
   sheet sets `direction` from it, so layout and selectors read one answer.
10. `appearance` is `none` initially, as on the web; the UA sheet sets
    `auto` on form controls and `acacia-split-view`. A winning `none`
    drops the replaceable UA control defaults. `base-select` keeps what
    `auto` keeps plus `::checkmark`, a 24px `select` minimum; `base` renders parts.
11. `apply_changed` compares a row's field and writes it in place so
    unchanged or repeated declarations keep existing storage.
12. Font-relative units follow CSS Values 4 § 6.1.1: font and line height
    resolve first, so `em`, `ch`, `ex`, `lh` measure the element's own
    (the parent's in `font-size`, `lh` in `line-height`). `StyleContext::fonts`
    gives `ch`/`ex` (else half an em) and `normal` (else 1.2em; `LineHeight::resolve_on_device_pixels` snaps metrics).
13. Math functions are typed per CSS Values 4 § 10.9. A
    `<length-percentage>` tree that needs its basis or an anchor stays an
    interned `LengthCalc`; the rest folds where it is parsed. Insets alone read
    `anchor()`; `CalcId::evaluate_anchored` is `None` where one has neither.
14. `img`, `video`, `svg` and `canvas` are inline by default and, as
    atomic inline boxes, stop `text-decoration` propagation.
15. `cascade::blockify` blockifies (CSS Display 3 § 2.7) the root,
    out-of-flow and floated boxes and flex/grid children, `::before` and
    `::after` too, through `display: contents` (`computed_display`).
16. Tables follow the HTML UA sheet (§15.3.8: `border-box`, 2px `border-spacing`,
    1px cell `padding`). `border-collapse`, `border-spacing` (animating),
    `caption-side` and `empty-cells` inherit, `table-layout` does not;
    `visibility: collapse` acts as `hidden` outside table tracks.
17. An option reads disabled state from itself and its parent optgroup.
18. Specificity unpacks `selectors` counts with an exact `[usize; 3]` fallback above 1023.

## Dependencies

- `acacia-ui-api` (property, state and authoring ids), `acacia-api-desc`,
  `acacia-core`, `acacia-curve`, `acacia-value`.
- `cssparser`, `cssparser-color` and `selectors` (with `precomputed-hash`) for the CSS
  grammar; `glam`, `serde`, `thiserror`, `bitflags`.
- Dependents: `acacia-ui` and its `core`, `compiler`, `layout`, `text`,
  `mount`, `draw`, `input`, `script`, `ffi` and `editor` crates;
  `acacia-editor-host`, `acacia-editor-app`, `acacia-tween`,
  `acacia-video`, `acacia-bindgen`, `acacia-dev-docs` and several editor
  crates.

## Features

- `test-support`: counts selector match attempts (`CanonicalSelector::take_match_attempts`);
  turned on by the `acacia-ui` and `acacia-ui-mount` dev-dependencies.

## Testing

- `src/tests/<module>/`: unit tests per module; `src/tests/lib/` covers the cascade end to end.
- Step: `breadth.acacia-ui-style`.

## Entry points

- `parse_stylesheet_with_diagnostics`, `parse_inline_style_with_diagnostics`
  and `rebase_css_urls`, called from `acacia-ui-core`'s CSS loader and
  `acacia-ui-compiler`.
- `StyleResolver::resolve_with_diagnostics`, `resolve_owned_box`, `resolve_picker_part`
  (`acacia-ui-mount`'s style pass); `parse_wide_color` (its color input).
- `style_authoring_fragment`, merged by `assemble_authoring_manifest`
  in `acacia-ui-compiler`.
