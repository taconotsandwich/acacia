use super::*;
use crate::custom::CustomProperties;
use crate::specified::{Declaration, presentation_declarations};
use crate::units;
use std::collections::BTreeSet;

/// Every canonical longhand with the identifier it must keep forever, and a
/// value the parser accepts for it.
///
/// Adding a longhand adds one row here and changes no other row. If a future
/// edit renumbers an existing property, this list stops matching.
pub(super) const PINNED: &[(u32, &str, &str)] = &[
    (1, "display", "flex"),
    (2, "position", "absolute"),
    (4, "visibility", "hidden"),
    (5, "pointer-events", "none"),
    (6, "cursor", "pointer"),
    (7, "z-index", "3"),
    (8, "overflow-x", "hidden"),
    (9, "overflow-y", "scroll"),
    (10, "container-type", "inline-size"),
    (11, "container-name", "card"),
    (12, "touch-action", "pan-x pinch-zoom"),
    (13, "user-select", "none"),
    (14, "overscroll-behavior-x", "contain"),
    (15, "overscroll-behavior-y", "none"),
    (16, "scrollbar-visibility", "hidden"),
    (17, "appearance", "none"),
    (18, "float", "left"),
    (19, "clear", "both"),
    (20, "flex-direction", "column"),
    (21, "flex-wrap", "wrap"),
    (22, "justify-content", "center"),
    (23, "align-items", "center"),
    (24, "align-self", "center"),
    (25, "flex-grow", "1"),
    (26, "flex-shrink", "0"),
    (27, "flex-basis", "10px"),
    (29, "align-content", "space-between"),
    (30, "row-gap", "4px"),
    (31, "column-gap", "8px"),
    (32, "order", "2"),
    (33, "justify-items", "center"),
    (34, "justify-self", "flex-end"),
    (40, "grid-template-columns", "1fr 2fr"),
    (41, "grid-template-rows", "auto"),
    (42, "grid-column", "1"),
    (43, "grid-row", "2"),
    (44, "grid-auto-columns", "40px 80px"),
    (45, "grid-auto-rows", "min-content"),
    (46, "grid-auto-flow", "column dense"),
    (47, "grid-template-areas", "\"a a\" \"b c\""),
    (60, "width", "10px"),
    (61, "height", "20px"),
    (62, "min-width", "1px"),
    (63, "min-height", "2px"),
    (64, "max-width", "100px"),
    (65, "max-height", "200px"),
    (66, "box-sizing", "border-box"),
    (67, "aspect-ratio", "16 / 9"),
    (80, "top", "1px"),
    (81, "right", "2px"),
    (82, "bottom", "3px"),
    (83, "left", "4px"),
    (90, "margin-top", "1px"),
    (91, "margin-right", "2px"),
    (92, "margin-bottom", "3px"),
    (93, "margin-left", "4px"),
    (100, "padding-top", "1px"),
    (101, "padding-right", "2px"),
    (102, "padding-bottom", "3px"),
    (103, "padding-left", "4px"),
    (110, "border-top-width", "1px"),
    (111, "border-right-width", "2px"),
    (112, "border-bottom-width", "3px"),
    (113, "border-left-width", "4px"),
    (120, "border-top-color", "red"),
    (121, "border-right-color", "green"),
    (122, "border-bottom-color", "blue"),
    (123, "border-left-color", "white"),
    (130, "border-top-left-radius", "1px"),
    (131, "border-top-right-radius", "2px"),
    (132, "border-bottom-right-radius", "3px"),
    (133, "border-bottom-left-radius", "4px"),
    (140, "border-image-source", "url(\"panel.png\")"),
    (141, "border-image-slice", "10 fill"),
    (142, "border-image-width", "4px"),
    (143, "border-image-repeat", "stretch"),
    (150, "background-color", "blue"),
    (151, "background-image", "url(\"bg.png\")"),
    (152, "background-size", "cover"),
    (153, "background-position", "center"),
    (154, "background-repeat", "no-repeat"),
    (155, "background-clip", "padding-box"),
    (156, "background-origin", "border-box"),
    (170, "color", "red"),
    (171, "font-family", "\"Roboto\""),
    (172, "font-size", "12px"),
    (173, "font-weight", "bold"),
    (174, "line-height", "1.5"),
    (175, "text-align", "center"),
    (176, "white-space", "pre-wrap"),
    (177, "letter-spacing", "2px"),
    (178, "word-spacing", "3px"),
    (179, "overflow-wrap", "break-word"),
    (180, "word-break", "keep-all"),
    (181, "text-overflow", "ellipsis"),
    (182, "text-decoration-line", "underline line-through"),
    (183, "text-decoration-color", "red"),
    (184, "text-decoration-thickness", "2px"),
    (185, "text-decoration-style", "wavy"),
    (186, "direction", "rtl"),
    (187, "text-transform", "uppercase"),
    (188, "font-style", "italic"),
    (190, "opacity", "0.5"),
    (191, "box-shadow", "0 2px 4px red"),
    (193, "transition-property", "opacity, margin"),
    (194, "transition-duration", "0.2s, 250ms"),
    (195, "transition-delay", "-1s"),
    (196, "transition-timing-function", "steps(4, jump-none)"),
    (197, "animation-name", "fade, none"),
    (198, "animation-duration", "0.2s, 250ms"),
    (199, "animation-delay", "-1s"),
    (200, "animation-iteration-count", "infinite, 2"),
    (201, "animation-direction", "alternate-reverse"),
    (202, "animation-fill-mode", "both"),
    (203, "animation-play-state", "paused"),
    (204, "animation-timing-function", "steps(4, jump-none)"),
    (210, "object-fit", "contain"),
    (211, "object-position", "left 25%"),
    (212, "image-rendering", "pixelated"),
    (220, "content", "\"mark\""),
    (230, "transform", "translate(10px, 20px) rotate(90deg)"),
    (231, "transform-origin", "left top"),
    (232, "translate", "10px 20px"),
    (233, "scale", "2"),
    (234, "rotate", "45deg"),
    (240, "outline-width", "2px"),
    (241, "outline-color", "#00ff00"),
    (242, "outline-style", "dashed"),
    (243, "outline-offset", "-1px"),
    (250, "clip-path", "circle(40% at 25% 75%)"),
    (260, "mask-image", "url(\"mask.png\")"),
    (261, "mask-mode", "luminance"),
    (262, "mask-origin", "padding-box"),
    (263, "mask-clip", "no-clip"),
    (264, "mask-size", "cover"),
    (265, "mask-position", "center"),
    (266, "mask-repeat", "no-repeat"),
    (270, "filter", "blur(4px) saturate(150%)"),
    (271, "backdrop-filter", "blur(2px) brightness(50%)"),
    (280, "scrollbar-size", "14px"),
    (281, "scrollbar-thumb-size", "2px"),
    (282, "scrollbar-hover-thumb-size", "6px"),
    (283, "scrollbar-thumb-min-length", "16px"),
    (284, "scrollbar-track-inset", "16px"),
    (285, "scrollbar-thumb-inset", "4px"),
    (286, "scrollbar-radius", "7px"),
    (287, "scrollbar-thumb-color", "#ffffff14"),
    (288, "scrollbar-track-color", "transparent"),
    (289, "scrollbar-hover-track-color", "#2c2c2c"),
    (290, "scrollbar-button-shape", "triangle"),
    (291, "scrollbar-button-breadth", "8px"),
    (292, "scrollbar-button-length", "6px"),
    (293, "scrollbar-button-inset", "4px"),
    (294, "scrollbar-button-radius", "1px"),
    (295, "scrollbar-button-tip-radius", "1.474px"),
    (296, "scrollbar-button-color", "#ffffff0b"),
    (297, "scrollbar-hover-button-color", "#ffffff6d"),
    (298, "scrollbar-active-button-color", "#ffffff0b"),
    (299, "scrollbar-active-button-shrink", "2px"),
    (300, "scrollbar-button-step", "10px"),
    (301, "scrollbar-track-press", "drag"),
    (302, "scrollbar-transition", "thumb-size 150ms ease-out 150ms"),
    (303, "scrollbar-width", "thin"),
    (304, "scrollbar-color", "red blue"),
    (305, "scrollbar-gutter", "stable both-edges"),
    (320, "mix-blend-mode", "multiply"),
    (321, "material", "url(\"glow.acaciadata\")"),
    (322, "isolation", "isolate"),
    (340, "fill", "#00ff00"),
    (341, "fill-rule", "evenodd"),
    (360, "text-stroke-width", "2px"),
    (361, "text-stroke-color", "red"),
    (362, "text-shadow", "2px 3px red"),
    (363, "font-size-fit", "8px 32px"),
    (364, "text-rendering", "geometricPrecision"),
    (365, "text-underline-offset", "4px"),
    (366, "text-decoration-skip-ink", "none"),
    (380, "scroll-behavior", "smooth"),
    (381, "scroll-snap-type", "y mandatory"),
    (382, "scroll-snap-align", "center"),
    (383, "overflow-anchor", "none"),
    (384, "anchor-name", "--anchor"),
    (385, "position-anchor", "--anchor"),
    (386, "position-area", "bottom span-right"),
    (387, "position-try-fallbacks", "flip-block"),
    (388, "interest-delay-start", "200ms"),
    (389, "interest-delay-end", "300ms"),
    (390, "nav-up", "#next"),
    (391, "nav-right", "#next"),
    (392, "nav-down", "#next"),
    (393, "nav-left", "#next"),
    (440, "perspective", "400px"),
    (441, "perspective-origin", "left 30%"),
    (442, "backface-visibility", "hidden"),
    (443, "hit-test-alpha", "0.5"),
    (460, "audio-cue-hover-start", "url(\"click.wav\")"),
    (461, "audio-cue-hover-end", "url(\"click.wav\")"),
    (462, "audio-cue-press-start", "url(\"click.wav\")"),
    (463, "audio-cue-press-end", "url(\"click.wav\")"),
    (464, "audio-cue-press-cancel", "url(\"click.wav\")"),
    (465, "audio-cue-click", "url(\"click.wav\")"),
    (466, "audio-cue-focus-start", "url(\"click.wav\")"),
    (467, "audio-cue-focus-end", "url(\"click.wav\")"),
    (468, "audio-cue-submit", "url(\"click.wav\")"),
    (469, "audio-cue-submit-cancel", "url(\"click.wav\")"),
    (470, "audio-cue-change", "url(\"click.wav\")"),
    (471, "audio-cue-command", "url(\"click.wav\")"),
    (472, "audio-cue-popup-start", "url(\"click.wav\")"),
    (473, "audio-cue-popup-end", "url(\"click.wav\")"),
    (474, "audio-cue-drag-start", "url(\"click.wav\")"),
    (475, "audio-cue-drag-end", "url(\"click.wav\")"),
    (476, "audio-cue-drag-cancel", "url(\"click.wav\")"),
    (477, "audio-cue-drag-over-start", "url(\"click.wav\")"),
    (478, "audio-cue-drag-over-end", "url(\"click.wav\")"),
    (479, "audio-cue-drag-over-cancel", "url(\"click.wav\")"),
    (480, "audio-cue-scroll-end", "url(\"click.wav\")"),
    (481, "audio-cue-mount-start", "url(\"click.wav\")"),
    (482, "audio-cue-transition-start", "url(\"click.wav\")"),
    (483, "audio-cue-transition-end", "url(\"click.wav\")"),
    (484, "audio-cue-transition-cancel", "url(\"click.wav\")"),
    (485, "audio-cue-animation-start", "url(\"click.wav\")"),
    (486, "audio-cue-animation-end", "url(\"click.wav\")"),
    (487, "audio-cue-animation-cancel", "url(\"click.wav\")"),
    (490, "audio-cue-volume", "0.5"),
    (500, "border-top-style", "solid"),
    (501, "border-right-style", "dotted"),
    (502, "border-bottom-style", "dashed"),
    (503, "border-left-style", "double"),
    (510, "vertical-align", "middle"),
    (511, "text-indent", "12px"),
    (512, "list-style-type", "decimal"),
    (513, "list-style-position", "inside"),
    (514, "unicode-bidi", "isolate"),
    (530, "box-decoration-break", "clone"),
    (531, "accent-color", "green"),
];

#[test]
fn longhand_ids_are_pinned_so_inserting_a_property_renumbers_nothing() {
    let declared: Vec<(u32, &str)> = longhands()
        .iter()
        .map(|descriptor| (descriptor.id().get(), descriptor.name()))
        .collect();
    let pinned: Vec<(u32, &str)> = PINNED.iter().map(|(id, name, _)| (*id, *name)).collect();
    assert_eq!(declared, pinned);
}

#[test]
fn longhand_ids_and_names_are_unique_and_never_zero() {
    const RETIRED_IDS: &[u32] = &[189];
    let ids: BTreeSet<u32> = longhands().iter().map(|d| d.id().get()).collect();
    let names: BTreeSet<&str> = longhands().iter().map(|d| d.name()).collect();
    assert_eq!(ids.len(), longhands().len(), "duplicate property id");
    assert_eq!(names.len(), longhands().len(), "duplicate property name");
    assert!(
        longhands().iter().all(|d| !d.id().is_zero()),
        "zero is reserved for 'no property'"
    );
    for retired in RETIRED_IDS {
        assert!(
            !ids.contains(retired),
            "retired property id {retired} must not be reused"
        );
    }
}

#[test]
fn longhand_ids_are_explicit_not_declaration_positions() {
    // Reserved ranges keep spare numbers in every group, so an identifier can
    // never coincide with its position in the table for the whole list.
    let positional = longhands()
        .iter()
        .enumerate()
        .all(|(index, d)| d.id().get() as usize == index || d.id().get() as usize == index + 1);
    assert!(!positional, "identifiers must not follow declaration order");

    let highest = longhands().last().expect("table is not empty").id().get() as usize;
    assert!(
        highest > longhands().len(),
        "reserved ranges must leave room for future longhands"
    );
}

#[test]
fn descriptors_are_ordered_by_id_so_lookup_can_binary_search() {
    assert!(
        longhands().windows(2).all(|w| w[0].id().get() < w[1].id().get()),
        "the table must be sorted by identifier"
    );
    for row in longhands() {
        let found = descriptor(row.id()).expect("every row is findable by its own id");
        assert_eq!(found.name(), row.name());
    }
}

#[test]
fn every_longhand_name_parses_back_to_its_own_identifier() {
    for (id, name, value) in PINNED {
        let declarations = presentation_declarations(name, value).expect("a pinned value is one the grammar accepts");
        assert_eq!(
            declarations.len(),
            1,
            "`{name}: {value}` must produce exactly one longhand"
        );
        assert_eq!(
            declarations[0].longhand().expect("a longhand").get(),
            *id,
            "`{name}` parsed into the wrong identifier"
        );
        assert_eq!(longhand_id(name), Some(UiPropertyId::new(*id)));
        assert_eq!(longhand_css_name(UiPropertyId::new(*id)), Some(*name));
        assert_eq!(
            descriptor_of(
                &declarations[0]
                    .value
                    .compute(&CustomProperties::default(), &units::Context::default())
                    .unwrap()
                    .value
            )
            .id()
            .get(),
            *id,
            "`{name}` resolved to the wrong descriptor"
        );
    }
}

#[test]
fn shorthands_have_no_identifier_and_are_not_longhands() {
    for name in shorthand_css_names() {
        assert!(is_shorthand(name), "`{name}` must be a shorthand");
        assert_eq!(
            longhand_id(name),
            None,
            "shorthand `{name}` must not receive an identifier"
        );
    }
    for row in longhands() {
        let name = row.name();
        assert!(!is_shorthand(name), "longhand `{name}` must not also be a shorthand");
        assert!(
            shorthand_longhands(name).is_empty(),
            "longhand `{name}` expands into nothing"
        );
    }
}

/// The longhand list a shorthand declares is what its expansion actually
/// writes, so `transition: margin 1s` animates exactly what `margin: 0` sets.
#[test]
fn every_shorthand_declares_the_longhands_its_expansion_writes() {
    let sample = [
        ("all", "initial"),
        ("flex", "1 1 auto"),
        ("flex-flow", "column wrap"),
        ("gap", "4px 8px"),
        ("place-items", "center flex-start"),
        ("place-content", "center space-between"),
        ("place-self", "center flex-end"),
        ("grid-template", "40px / 1fr 2fr"),
        ("grid-area", "1 / 2 / 3 / 4"),
        ("container", "card / inline-size"),
        ("overflow", "clip scroll"),
        ("overscroll-behavior", "contain none"),
        ("interest-delay", "100ms 200ms"),
        ("margin", "1px"),
        ("padding", "2px"),
        ("inset", "1px 2px 3px 4px"),
        ("border", "2px solid red"),
        ("border-top", "1px solid red"),
        ("border-right", "1px dotted green"),
        ("border-bottom", "1px dashed blue"),
        ("border-left", "1px double white"),
        ("border-width", "3px"),
        ("border-style", "solid"),
        ("border-color", "red"),
        ("border-radius", "4px"),
        ("border-image", "url(\"panel.png\") 10 fill"),
        ("background", "url(\"bg.png\") center / cover no-repeat white"),
        ("mask", "url(\"mask.png\") center / contain no-repeat alpha"),
        ("font", "italic bold 16px/1.5 \"Inter\", sans-serif"),
        ("transition", "opacity 1s ease-in 2s"),
        ("animation", "fade 1s ease-in 2s 3 reverse both paused"),
        ("text-decoration", "underline wavy 2px red"),
        ("outline", "2px dashed red"),
        ("text-stroke", "2px red"),
        ("audio-cue-hover", "url(\"hover.wav\")"),
        ("audio-cue-press", "url(\"press.wav\")"),
        ("audio-cue-focus", "url(\"focus.wav\")"),
        ("audio-cue-popup", "url(\"popup.wav\")"),
        ("audio-cue-drag", "url(\"drag.wav\")"),
        ("audio-cue-drag-over", "url(\"drag-over.wav\")"),
        ("audio-cue-mount", "url(\"mount.wav\")"),
    ];
    let names: Vec<&str> = shorthand_css_names().collect();
    let sampled: Vec<&str> = sample.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, sampled, "every shorthand must be exercised here");

    for (name, value) in sample {
        let written: Vec<UiPropertyId> = presentation_declarations(name, value)
            .expect("a sampled value is one the grammar accepts")
            .iter()
            .filter_map(Declaration::longhand)
            .collect();
        assert!(!written.is_empty(), "`{name}: {value}` must expand");
        assert_eq!(
            written,
            shorthand_longhands(name),
            "`{name}` declares longhands its expansion does not write"
        );
    }
}

#[test]
fn unknown_names_have_no_identifier() {
    assert_eq!(longhand_id("wiggle"), None);
    assert!(!is_shorthand("wiggle"));
    assert_eq!(longhand_css_name(UiPropertyId::ZERO), None);
    assert_eq!(longhand_css_name(UiPropertyId::new(u32::MAX)), None);
    assert!(descriptor_by_name("wiggle").is_none());
    assert!(descriptor(UiPropertyId::new(u32::MAX)).is_none());
}
