use super::id_tests::PINNED;
use super::*;
use crate::computed::ComputedStyle;

/// The sample value pinned for `name`, which differs from its initial value
/// wherever the property has more than one value.
fn sample(name: &str) -> &'static str {
    PINNED
        .iter()
        .find(|(_, pinned, _)| *pinned == name)
        .map(|(_, _, value)| *value)
        .expect("every longhand is pinned with a sample value")
}

/// A style with one longhand set from its pinned sample value.
fn style_with(row: &UIPropertyDescriptor) -> ComputedStyle {
    let value = sample(row.name());
    let parsed = row
        .parse_value(value)
        .unwrap_or_else(|error| panic!("`{}: {value}` must parse: {error}", row.name()));
    let mut style = ComputedStyle::default();
    row.apply(&mut style, &parsed);
    style
}

#[test]
fn computed_snapshots_restore_every_longhand_including_custom_apply_rules() {
    for row in longhands() {
        let original = style_with(row);
        let snapshot = row
            .computed_declaration(&original)
            .unwrap_or_else(|| panic!("{} cannot be read", row.name()));
        assert_eq!(snapshot.id(), row.id());
        let mut restored = ComputedStyle::default();
        row.apply(&mut restored, &snapshot);
        assert!(!row.changed(&original, &restored), "{} did not restore", row.name());
    }
}

#[test]
fn every_longhand_has_exactly_one_descriptor() {
    assert_eq!(longhands().len(), PINNED.len());
    for (id, name, _) in PINNED {
        let by_name = descriptor_by_name(name).unwrap_or_else(|| panic!("`{name}` has no descriptor"));
        let by_id = descriptor(UiPropertyId::new(*id)).unwrap_or_else(|| panic!("`{name}`'s id has no descriptor"));
        assert!(
            std::ptr::eq(by_name, by_id),
            "`{name}` must have one descriptor, not two"
        );
    }
}

/// The initial value is written down as CSS text and must mean exactly what
/// `ComputedStyle::default()` already holds, so there is one initial value per
/// property rather than two that can drift apart.
#[test]
fn initial_values_round_trip_through_the_grammar_and_the_cascade() {
    let initial = ComputedStyle::default();
    for row in longhands() {
        let name = row.name();
        let text = row.initial();
        let parsed = row
            .parse_value(text)
            .unwrap_or_else(|error| panic!("`{name}: {text}` is the initial value and must parse: {error}"));
        assert_eq!(
            parsed.id(),
            row.id(),
            "`{name}`'s initial value parsed into another longhand"
        );
        let mut style = ComputedStyle::default();
        row.apply(&mut style, &parsed);
        assert_eq!(
            style, initial,
            "applying `{name}: {text}` must leave the initial style untouched"
        );
    }
}

#[test]
fn a_style_that_did_not_change_damages_nothing() {
    let style = ComputedStyle::default();
    assert_eq!(damage_between(&style, &style), UIDamage::NONE);
}

/// One property's change damages exactly what its own row declares, so the
/// restyle never rebuilds more (or less) than the change costs.
#[test]
fn every_longhand_damages_exactly_what_its_row_declares() {
    let initial = ComputedStyle::default();
    for row in longhands() {
        let style = style_with(row);
        let damage = damage_between(&initial, &style);
        if row.changed(&initial, &style) {
            assert_eq!(
                damage,
                row.damage(),
                "`{}: {}` must damage what its row declares",
                row.name(),
                sample(row.name())
            );
        } else {
            assert_eq!(
                damage,
                UIDamage::NONE,
                "`{}` did not change, so nothing may be rebuilt",
                row.name()
            );
        }
    }
}

/// Damage classes documented against CSS behavior. A geometric property costs
/// layout, a painted one costs paint, a property every consumer reads live
/// costs nothing, and only a promoted property costs compositing.
#[test]
fn damage_classes_match_documented_css_behavior() {
    let expected: &[(&str, UIDamage)] = &[
        ("display", UIDamage::LAYOUT | UIDamage::PAINT),
        ("position", UIDamage::LAYOUT | UIDamage::PAINT),
        ("width", UIDamage::LAYOUT),
        ("margin-top", UIDamage::LAYOUT),
        ("padding-left", UIDamage::LAYOUT),
        ("align-content", UIDamage::LAYOUT),
        ("row-gap", UIDamage::LAYOUT),
        ("column-gap", UIDamage::LAYOUT),
        ("box-sizing", UIDamage::LAYOUT),
        ("aspect-ratio", UIDamage::LAYOUT),
        ("grid-auto-columns", UIDamage::LAYOUT),
        ("grid-auto-rows", UIDamage::LAYOUT),
        ("grid-auto-flow", UIDamage::LAYOUT),
        // A border occupies space as well as ink.
        ("border-top-width", UIDamage::LAYOUT | UIDamage::PAINT),
        ("font-size", UIDamage::LAYOUT | UIDamage::PAINT),
        ("line-height", UIDamage::LAYOUT | UIDamage::PAINT),
        // A rounded corner clips ink; it never moves a box.
        ("border-top-left-radius", UIDamage::PAINT),
        // An outline is drawn outside every edge a box has, so however thick
        // or far out it is drawn, it takes no space from anything.
        ("outline-width", UIDamage::PAINT),
        ("outline-offset", UIDamage::PAINT),
        ("outline-style", UIDamage::PAINT),
        // A clip path cuts ink and decides what the pointer can reach; it takes
        // no room from anything, so it never costs layout.
        ("clip-path", UIDamage::PAINT),
        // A mask scales what a subtree already drew: the boxes keep the room
        // and the positions they were given, so it costs no layout either.
        ("mask-image", UIDamage::PAINT),
        // A blend changes how a drawn subtree lands, never where.
        ("mix-blend-mode", UIDamage::PAINT),
        ("-acacia-material", UIDamage::PAINT),
        ("background-color", UIDamage::PAINT),
        // A stroke is drawn along the glyphs the text already has.
        ("-webkit-text-stroke-width", UIDamage::PAINT),
        ("-webkit-text-stroke-color", UIDamage::PAINT),
        ("-webkit-text-fill-color", UIDamage::PAINT),
        ("text-shadow", UIDamage::PAINT),
        ("text-fit", UIDamage::LAYOUT | UIDamage::PAINT),
        ("text-rendering", UIDamage::PAINT),
        ("box-shadow", UIDamage::PAINT),
        ("visibility", UIDamage::PAINT),
        ("z-index", UIDamage::PAINT),
        // `order` moves a box in the one traversal layout and paint share.
        ("order", UIDamage::LAYOUT | UIDamage::PAINT),
        // An overflow axis both makes the box a scroll container and cuts
        // what its descendants paint.
        ("overflow-x", UIDamage::LAYOUT | UIDamage::PAINT),
        ("overflow-y", UIDamage::LAYOUT | UIDamage::PAINT),
        // A box has to be laid out to be measured, and it is measured to be
        // asked; the name it is asked by moves nothing on screen.
        ("container-type", UIDamage::LAYOUT),
        ("opacity", UIDamage::PAINT | UIDamage::COMPOSITE),
        // Hit testing and the pointer read these live.
        ("cursor", UIDamage::NONE),
        ("pointer-events", UIDamage::NONE),
        ("user-select", UIDamage::NONE),
        ("container-name", UIDamage::NONE),
        // Gesture arbitration reads this when a gesture starts.
        ("touch-action", UIDamage::NONE),
        // Scroll routing reads these when a wheel or a pan is routed.
        ("overscroll-behavior-x", UIDamage::NONE),
        ("overscroll-behavior-y", UIDamage::NONE),
        // Tip radius paints onto button glyphs.
        ("-acacia-scrollbar-glyph-radius", UIDamage::PAINT),
        // What a press on the bar does or how far a button steps is read when
        // the pointer event lands.
        ("-acacia-scrollbar-step", UIDamage::NONE),
        ("-acacia-scrollbar-track-press", UIDamage::NONE),
        // Declaring a transition changes nothing on screen by itself.
        ("transition-property", UIDamage::NONE),
        ("transition-duration", UIDamage::NONE),
        ("transition-delay", UIDamage::NONE),
        ("transition-timing-function", UIDamage::NONE),
        // Nor does declaring an animation: what its keys move is what costs.
        ("animation-name", UIDamage::NONE),
        ("animation-duration", UIDamage::NONE),
        ("animation-delay", UIDamage::NONE),
        ("animation-iteration-count", UIDamage::NONE),
        ("animation-direction", UIDamage::NONE),
        ("animation-fill-mode", UIDamage::NONE),
        ("animation-play-state", UIDamage::NONE),
        ("animation-timing-function", UIDamage::NONE),
        // A transform maps a subtree that has already been laid out, so it
        // costs the ink and never the boxes.
        ("transform", UIDamage::PAINT),
        ("transform-origin", UIDamage::PAINT),
        ("translate", UIDamage::PAINT),
        ("scale", UIDamage::PAINT),
        ("rotate", UIDamage::PAINT),
        // So does the eye a subtree is seen from, and which way it faces.
        ("perspective", UIDamage::PAINT),
        ("perspective-origin", UIDamage::PAINT),
        ("backface-visibility", UIDamage::PAINT),
        ("-acacia-hit-test-alpha", UIDamage::NONE),
    ];
    for (name, damage) in expected {
        let row = descriptor_by_name(name).expect("a documented longhand");
        assert_eq!(row.damage(), *damage, "`{name}` damages the wrong thing");
    }

    let free: Vec<&str> = longhands()
        .iter()
        .filter(|row| row.damage() == UIDamage::NONE)
        .map(UIPropertyDescriptor::name)
        .collect();
    assert_eq!(
        free,
        [
            "pointer-events",
            "cursor",
            "container-name",
            "touch-action",
            "user-select",
            "overscroll-behavior-x",
            "overscroll-behavior-y",
            "transition-property",
            "transition-duration",
            "transition-delay",
            "transition-timing-function",
            "animation-name",
            "animation-duration",
            "animation-delay",
            "animation-iteration-count",
            "animation-direction",
            "animation-fill-mode",
            "animation-play-state",
            "animation-timing-function",
            "scroll-behavior",
            "scroll-snap-type",
            "scroll-snap-align",
            "overflow-anchor",
            "anchor-name",
            "position-anchor",
            "position-area",
            "position-try-fallbacks",
            "interest-delay-start",
            "interest-delay-end",
            "nav-up",
            "nav-right",
            "nav-down",
            "nav-left",
            "scroll-snap-stop",
            "-acacia-scrollbar-step",
            "-acacia-scrollbar-track-press",
            "-acacia-hit-test-alpha",
            "-acacia-audio-cue-pointerenter",
            "-acacia-audio-cue-pointerleave",
            "-acacia-audio-cue-pointerdown",
            "-acacia-audio-cue-pointerup",
            "-acacia-audio-cue-pointercancel",
            "-acacia-audio-cue-click",
            "-acacia-audio-cue-focus",
            "-acacia-audio-cue-blur",
            "-acacia-audio-cue-submit",
            "-acacia-audio-cue-cancel",
            "-acacia-audio-cue-change",
            "-acacia-audio-cue-command",
            "-acacia-audio-cue-toggle-open",
            "-acacia-audio-cue-toggle-close",
            "-acacia-audio-cue-dragstart",
            "-acacia-audio-cue-dragend",
            "-acacia-audio-cue-dragend-cancel",
            "-acacia-audio-cue-dragenter",
            "-acacia-audio-cue-drop",
            "-acacia-audio-cue-dragleave",
            "-acacia-audio-cue-scrollend",
            "-acacia-audio-cue-mount",
            "-acacia-audio-cue-transitionstart",
            "-acacia-audio-cue-transitionend",
            "-acacia-audio-cue-transitioncancel",
            "-acacia-audio-cue-animationstart",
            "-acacia-audio-cue-animationend",
            "-acacia-audio-cue-animationcancel",
            "-acacia-audio-cue-volume",
            "scroll-padding-top",
            "scroll-padding-right",
            "scroll-padding-bottom",
            "scroll-padding-left",
            "scroll-margin-top",
            "scroll-margin-right",
            "scroll-margin-bottom",
            "scroll-margin-left"
        ],
        "a property that rebuilds nothing must be deliberate"
    );

    for row in longhands() {
        assert!(
            !row.damage().contains(UIDamage::COMPOSITE) || row.damage().contains(UIDamage::PAINT),
            "`{}` is composited, so a cascade change must still repaint",
            row.name()
        );
    }
}

/// CSS inherits visibility, text, `pointer-events`, `cursor`, `image-rendering`,
/// SVG fill/stroke, and `scrollbar-color` (while `scrollbar-width` and
/// `user-select` are not inherited per CSS Scrollbars 1 § 3 and CSS Basic UI 4
/// § 6.1).
///
/// The engine's `-acacia-scrollbar-*` properties inherit so an author decides
/// once, at the top of a screen, how every list under it configures scrollbar
/// behaviour.
///
/// The table properties CSS 2.1 §17 marks inherited do so: every cell of a
/// table takes the table's `border-collapse`, `border-spacing`,
/// `caption-side` and `empty-cells`.
#[test]
fn inheritance_matches_documented_css_behavior() {
    let inherited: Vec<&str> = longhands()
        .iter()
        .filter(|row| row.is_inherited())
        .map(UIPropertyDescriptor::name)
        .collect();
    assert_eq!(
        inherited,
        [
            "visibility",
            "pointer-events",
            "cursor",
            "color",
            "font-family",
            "font-size",
            "font-weight",
            "line-height",
            "text-align",
            "white-space",
            "letter-spacing",
            "word-spacing",
            "overflow-wrap",
            "word-break",
            "direction",
            "text-transform",
            "font-style",
            "image-rendering",
            "scrollbar-color",
            "fill",
            "fill-rule",
            "-webkit-text-stroke-width",
            "-webkit-text-stroke-color",
            "text-shadow",
            "text-fit",
            "text-rendering",
            "text-underline-offset",
            "text-decoration-skip-ink",
            "interest-delay-start",
            "interest-delay-end",
            "stroke",
            "-acacia-scrollbar-step",
            "-acacia-scrollbar-track-press",
            "-acacia-scrollbar-glyph-radius",
            "-webkit-text-fill-color",
            "stroke-linecap",
            "stroke-linejoin",
            "-acacia-audio-cue-volume",
            "text-indent",
            "list-style-type",
            "list-style-position",
            "accent-color",
            "border-collapse",
            "border-spacing",
            "caption-side",
            "empty-cells",
        ]
    );
}

#[test]
fn only_inheriting_longhands_reach_a_child() {
    let initial = ComputedStyle::default();
    for row in longhands() {
        let parent = style_with(row);
        let child = inherited_from(&parent);
        if row.is_inherited() {
            assert!(
                !row.changed(&parent, &child),
                "`{}` inherits, so the child must hold the parent's value",
                row.name()
            );
        } else {
            assert!(
                !row.changed(&initial, &child),
                "`{}` does not inherit, so the child must hold its initial value",
                row.name()
            );
        }
    }
}

/// Every longhand that interpolates says how, and every longhand that says
/// nothing applies at once.
#[test]
fn interpolation_covers_every_animatable_longhand() {
    let animated: Vec<(&str, UIInterpolation)> = longhands()
        .iter()
        .filter(|row| row.interpolation() != UIInterpolation::Discrete)
        .map(|row| (row.name(), row.interpolation()))
        .collect();
    assert_eq!(
        animated,
        [
            ("z-index", UIInterpolation::Number),
            ("flex-grow", UIInterpolation::Number),
            ("flex-shrink", UIInterpolation::Number),
            ("flex-basis", UIInterpolation::Length),
            ("row-gap", UIInterpolation::Length),
            ("column-gap", UIInterpolation::Length),
            ("order", UIInterpolation::Number),
            ("width", UIInterpolation::Length),
            ("height", UIInterpolation::Length),
            ("min-width", UIInterpolation::Length),
            ("min-height", UIInterpolation::Length),
            ("max-width", UIInterpolation::Length),
            ("max-height", UIInterpolation::Length),
            ("aspect-ratio", UIInterpolation::Number),
            ("top", UIInterpolation::Length),
            ("right", UIInterpolation::Length),
            ("bottom", UIInterpolation::Length),
            ("left", UIInterpolation::Length),
            ("margin-top", UIInterpolation::Length),
            ("margin-right", UIInterpolation::Length),
            ("margin-bottom", UIInterpolation::Length),
            ("margin-left", UIInterpolation::Length),
            ("padding-top", UIInterpolation::Length),
            ("padding-right", UIInterpolation::Length),
            ("padding-bottom", UIInterpolation::Length),
            ("padding-left", UIInterpolation::Length),
            ("border-top-width", UIInterpolation::Length),
            ("border-right-width", UIInterpolation::Length),
            ("border-bottom-width", UIInterpolation::Length),
            ("border-left-width", UIInterpolation::Length),
            ("border-top-color", UIInterpolation::Color),
            ("border-right-color", UIInterpolation::Color),
            ("border-bottom-color", UIInterpolation::Color),
            ("border-left-color", UIInterpolation::Color),
            ("border-top-left-radius", UIInterpolation::Length),
            ("border-top-right-radius", UIInterpolation::Length),
            ("border-bottom-right-radius", UIInterpolation::Length),
            ("border-bottom-left-radius", UIInterpolation::Length),
            ("background-color", UIInterpolation::Color),
            ("background-position", UIInterpolation::Vector),
            ("color", UIInterpolation::Color),
            ("font-size", UIInterpolation::Number),
            ("font-weight", UIInterpolation::Number),
            ("line-height", UIInterpolation::Number),
            ("letter-spacing", UIInterpolation::Length),
            ("word-spacing", UIInterpolation::Length),
            ("text-decoration-color", UIInterpolation::Color),
            ("text-decoration-thickness", UIInterpolation::Length),
            ("opacity", UIInterpolation::Number),
            ("box-shadow", UIInterpolation::Shadow),
            ("object-position", UIInterpolation::Vector),
            ("transform", UIInterpolation::Transform),
            ("transform-origin", UIInterpolation::Vector),
            ("translate", UIInterpolation::Vector),
            ("scale", UIInterpolation::Vector),
            ("rotate", UIInterpolation::Number),
            ("outline-width", UIInterpolation::Length),
            ("outline-color", UIInterpolation::Color),
            ("outline-offset", UIInterpolation::Length),
            ("clip-path", UIInterpolation::ClipPath),
            ("mask-position", UIInterpolation::Vector),
            ("filter", UIInterpolation::Filter),
            ("backdrop-filter", UIInterpolation::Filter),
            ("fill", UIInterpolation::Color),
            ("-webkit-text-stroke-width", UIInterpolation::Length),
            ("-webkit-text-stroke-color", UIInterpolation::Color),
            ("text-shadow", UIInterpolation::Shadow),
            ("text-underline-offset", UIInterpolation::Length),
            ("stroke", UIInterpolation::Color),
            ("-webkit-text-fill-color", UIInterpolation::Color),
            ("perspective", UIInterpolation::Length),
            ("perspective-origin", UIInterpolation::Vector),
            ("-acacia-hit-test-alpha", UIInterpolation::Number),
            ("text-indent", UIInterpolation::Length),
            ("accent-color", UIInterpolation::Color),
            ("scroll-padding-top", UIInterpolation::Length),
            ("scroll-padding-right", UIInterpolation::Length),
            ("scroll-padding-bottom", UIInterpolation::Length),
            ("scroll-padding-left", UIInterpolation::Length),
            ("scroll-margin-top", UIInterpolation::Length),
            ("scroll-margin-right", UIInterpolation::Length),
            ("scroll-margin-bottom", UIInterpolation::Length),
            ("scroll-margin-left", UIInterpolation::Length),
            ("border-spacing", UIInterpolation::Vector),
        ]
    );

    for (name, _) in &animated {
        let row = descriptor_by_name(name).expect("an animating longhand");
        let style = style_with(row);
        let value = row
            .animatable_value(&style)
            .unwrap_or_else(|| panic!("`{name}` interpolates, so it must yield a value"));
        let mut written = ComputedStyle::default();
        row.set_animatable_value(&mut written, &value);
        assert!(
            !row.changed(&style, &written),
            "`{name}` must write back the value it read"
        );
    }
}

#[test]
fn a_discrete_longhand_has_no_interpolated_value() {
    for row in longhands() {
        if row.interpolation() != UIInterpolation::Discrete {
            continue;
        }
        assert!(
            row.animatable_value(&style_with(row)).is_none(),
            "`{}` applies at once, so it must not offer a value to blend",
            row.name()
        );
    }
}

/// Each row declares the canonical payloads its value takes. The few whose
/// computed value has no payload yet are listed here, so the gap can only
/// shrink and never grow unnoticed.
#[test]
fn value_kinds_are_declared_and_the_remaining_gaps_are_known() {
    let missing: Vec<&str> = longhands()
        .iter()
        .filter(|row| row.value_kinds().is_empty())
        .map(UIPropertyDescriptor::name)
        .collect();
    assert_eq!(
        missing,
        [
            "grid-template-areas",
            "border-image-slice",
            "border-image-width",
            "background-size",
            "background-repeat",
            "animation-iteration-count",
            "animation-direction",
            "animation-fill-mode",
            "animation-play-state",
            "mask-size",
            "mask-repeat",
            "scrollbar-color",
            "text-fit",
            "scroll-snap-type",
            "scroll-snap-align",
            "grid-row-start",
            "grid-row-end",
            "grid-column-start",
            "grid-column-end",
        ],
        "a longhand may only lose its canonical payload deliberately"
    );

    for row in longhands() {
        let kinds = row.value_kinds();
        let unique: std::collections::BTreeSet<_> = kinds.iter().collect();
        assert_eq!(unique.len(), kinds.len(), "`{}` lists a payload kind twice", row.name());
    }
}

/// The control an editor offers must accept values this property's own grammar
/// parses, so an editor never writes CSS the runtime then drops.
///
/// A row's keyword list and its control answer different questions: the list
/// says which keywords are values of this property, whatever else it takes,
/// and the control says how one is edited. So every published keyword must
/// parse whether or not the control is the keyword one -- `width` takes `auto`
/// and is still edited as a length.
#[test]
fn editor_controls_offer_values_the_grammar_accepts() {
    for row in longhands() {
        let name = row.name();
        for keyword in row.keywords() {
            let parsed = row
                .parse_value(keyword)
                .unwrap_or_else(|error| panic!("`{name}: {keyword}` must parse: {error}"));
            assert_eq!(parsed.id(), row.id());
        }
        match row.editor_control() {
            UIEditorControl::Keyword => {
                assert!(
                    !row.keywords().is_empty(),
                    "`{name}` offers keywords, so it must publish them"
                );
            }
            UIEditorControl::Length => {
                row.parse_value("10px")
                    .unwrap_or_else(|error| panic!("`{name}` edits a length: {error}"));
            }
            UIEditorControl::Color => {
                row.parse_value("red")
                    .unwrap_or_else(|error| panic!("`{name}` edits a color: {error}"));
            }
            UIEditorControl::Integer => {
                row.parse_value("3")
                    .unwrap_or_else(|error| panic!("`{name}` edits an integer: {error}"));
            }
            UIEditorControl::Number { min, max } => {
                assert!(min <= max, "`{name}` has an empty range");
                row.parse_value(&format!("{min}"))
                    .unwrap_or_else(|error| panic!("`{name}` edits a number from {min}: {error}"));
            }
            UIEditorControl::Text => {}
        }
    }
}

/// A value the grammar rejects is refused, never stored and silently ignored.
#[test]
fn an_unparsable_value_is_refused() {
    for row in longhands() {
        assert_eq!(
            row.parse_value("!"),
            Err(UIPropertyParseError::InvalidValue { property: row.name() })
        );
    }
}

#[test]
fn a_complete_value_rejects_trailing_input() {
    let row = descriptor_by_name("width").unwrap();
    assert_eq!(
        row.parse_value("10px junk"),
        Err(UIPropertyParseError::TrailingInput { property: "width" })
    );
    assert_eq!(
        row.parse_value("10px /* accepted trailing comment */"),
        row.parse_value("10px")
    );
    let mut parser = cssparser::Parser::new("10px junk");
    assert_eq!(row.parse(&mut parser), row.parse_value("10px"));
    assert!(parser.expect_ident_matching("junk").is_ok());
}
