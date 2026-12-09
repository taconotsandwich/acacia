use super::id_tests::PINNED;
use super::*;
use crate::computed::ComputedStyle;
use acacia_ui_api::{AbiType, UiLengthPercentage, UiPropertyValueData, UiSliceRef, UiStringRef};

/// The bytes a value read here refers to, laid out as a message lays them out.
#[derive(Default)]
struct Arena(Vec<u8>);

impl UiValueArena for Arena {
    fn push_str(&mut self, text: &str) -> UiStringRef {
        if text.is_empty() {
            return UiStringRef::EMPTY;
        }
        let offset = self.0.len() as u32;
        self.0.extend_from_slice(text.as_bytes());
        UiStringRef {
            offset,
            byte_len: text.len() as u32,
        }
    }

    fn push_slice<T: AbiType>(&mut self, items: &[T]) -> UiSliceRef<T> {
        if items.is_empty() {
            return UiSliceRef::EMPTY;
        }
        let (size, align) = (T::ABI_SIZE as usize, T::ABI_ALIGN as usize);
        let start = self.0.len().div_ceil(align) * align;
        self.0.resize(start + items.len() * size, 0);
        for (item, bytes) in items.iter().zip(self.0[start..].chunks_exact_mut(size)) {
            item.abi_write(bytes);
        }
        UiSliceRef::new(start as u32, items.len() as u32)
    }
}

/// A style holding `name: text`, and the value read back from it.
fn read(name: &str, text: &str) -> (ComputedStyle, Arena, Option<UiPropertyValue>) {
    let row = descriptor_by_name(name).unwrap_or_else(|| panic!("`{name}` has no descriptor"));
    let parsed = row
        .parse_value(text)
        .unwrap_or_else(|error| panic!("`{name}: {text}` must parse: {error}"));
    let mut style = ComputedStyle::default();
    row.apply(&mut style, &parsed);
    let mut arena = Arena::default();
    let value = row.value_of(&style, &mut arena);
    (style, arena, value)
}

/// Whether `name: text` reads back, having checked that what was read
/// writes the same style when it does.
fn reads_back(name: &str, text: &str) -> bool {
    let row = descriptor_by_name(name).unwrap();
    let (style, arena, value) = read(name, text);
    let Some(value) = value else {
        return false;
    };
    let declaration = row
        .declaration_from_value(&value, &arena.0)
        .unwrap_or_else(|refusal| panic!("`{name}: {text}` read as a value the row refuses: {refusal:?}"));
    let mut written = ComputedStyle::default();
    row.apply(&mut written, &declaration);
    assert!(
        !row.changed(&style, &written),
        "`{name}: {text}` read as a value that writes something else"
    );
    true
}

fn readable() -> impl Iterator<Item = &'static UiPropertyDescriptor> {
    longhands()
        .iter()
        .filter(|row| row.access().allows(UiPropertyAccess::READ))
}

/// A row is readable exactly when it is writable: the same typed kinds
/// carry the value both ways.
#[test]
fn every_row_with_a_typed_form_reads_and_writes() {
    for row in longhands() {
        let access = row.access();
        assert_eq!(
            access.allows(UiPropertyAccess::READ),
            access.allows(UiPropertyAccess::WRITE),
            "`{}` must read exactly when it writes",
            row.name()
        );
        assert_eq!(
            access.allows(UiPropertyAccess::WRITE),
            !row.value_kinds().is_empty(),
            "`{}` writes exactly when it has a value kind",
            row.name()
        );
    }
}

/// Four initial values are the absence of something the typed kinds only
/// name the presence of -- `mask-image` reads images as `background-image`
/// does. They are listed so that a fifth cannot join them unnoticed.
#[test]
fn initial_values_read_back_as_what_writes_them() {
    let unread: Vec<_> = readable()
        .filter(|row| !reads_back(row.name(), row.initial()))
        .map(UiPropertyDescriptor::name)
        .collect();
    assert_eq!(
        unread,
        ["background-image", "transition-property", "content", "mask-image"]
    );
}

#[test]
fn pinned_samples_read_back_as_what_writes_them() {
    let unread: Vec<_> = PINNED
        .iter()
        .filter(|(_, name, _)| {
            descriptor_by_name(name)
                .unwrap()
                .access()
                .allows(UiPropertyAccess::READ)
        })
        .filter(|(_, name, value)| !reads_back(name, value))
        .map(|(_, name, value)| format!("{name}: {value}"))
        .collect();
    assert_eq!(
        unread,
        [
            // Two rules, a shorthand's four longhands, lists of several
            // durations, and compound `auto <length>`: each is more than one
            // typed value says.
            "text-decoration-line: underline line-through",
            "transition-property: opacity, margin",
            "transition-duration: 0.2s, 250ms",
            "animation-duration: 0.2s, 250ms",
            "contain-intrinsic-block-size: auto 24px",
        ]
    );
}

#[test]
fn authored_values_read_back_as_what_writes_them() {
    for (name, text) in [
        ("contain-intrinsic-block-size", "24px"),
        ("contain-intrinsic-block-size", "none"),
        ("width", "37.5%"),
        ("margin-left", "auto"),
        ("z-index", "-4"),
        ("outline-color", "currentcolor"),
        ("-webkit-text-fill-color", "currentcolor"),
        ("-webkit-text-fill-color", "#112233"),
        ("color", "rgba(10, 20, 30, 0.5)"),
        ("line-height", "1.4"),
        ("line-height", "150%"),
        ("font-size", "18px"),
        ("outline-width", "3px"),
        ("outline-offset", "-4px"),
        ("text-decoration-line", "line-through"),
        ("background-image", "url(panel.png)"),
        ("background-image", "linear-gradient(0.5rad, red, black 80%)"),
        (
            "background-image",
            "radial-gradient(circle at 10px 20%, red 10px, blue)",
        ),
        ("background-position", "12px 30%"),
        ("transform", "translate(10px, 20%) scale(2, 3) rotate(0.5rad)"),
        ("transform-origin", "10px 80%"),
        ("translate", "5px 10%"),
        ("scale", "1.5"),
        ("rotate", "0.5rad"),
        (
            "transform",
            "perspective(400px) translate3d(1px, 2px, 3px) rotate3d(1, 1, 0, 0.5rad) scale3d(1, 2, -1)",
        ),
        (
            "transform",
            "matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, -0.0025, 10, 20, 0, 1)",
        ),
        ("perspective", "250px"),
        ("perspective", "none"),
        ("perspective-origin", "10px 80%"),
        ("text-rendering", "geometricPrecision"),
        ("backface-visibility", "hidden"),
        ("-acacia-hit-test-alpha", "0.5"),
        ("filter", "contrast(0.5) brightness(2) blur(3px)"),
        ("box-shadow", "inset 2px 3px 4px -1px red, 1px 1px blue"),
        ("clip-path", "inset(2px round 40px 30px 20px 10px / 10% 20% 25% 40%)"),
        ("clip-path", "circle(20px at 10px 50%)"),
        ("clip-path", "ellipse(20px 40% at 10px 50%)"),
        ("clip-path", "polygon(evenodd, 0px 0px, 100% 0px, 50% 100%)"),
        ("grid-template-columns", "40px 2fr min-content"),
        (
            "grid-template-columns",
            "repeat(3, minmax(20px, 1fr) fit-content(50%)) 10px",
        ),
        (
            "grid-template-rows",
            "minmax(10px, auto) repeat(auto-fill, 20px) minmax(min-content, 30%)",
        ),
        ("grid-auto-rows", "minmax(10px, 1fr) 20px"),
        ("transition-property", "opacity, width"),
        ("transition-duration", "0.25s"),
        ("transition-delay", "-0.25s"),
        (
            "transition-timing-function",
            "ease-in, steps(4, jump-both), cubic-bezier(0.2, -0.5, 0.7, 1.5)",
        ),
        ("animation-name", "fade, none"),
        ("content", "\"x\""),
        ("overflow-anchor", "none"),
        ("anchor-name", "--tip"),
        ("anchor-name", "none"),
        ("position-anchor", "auto"),
        ("position-anchor", "none"),
        ("position-anchor", "--tip"),
        ("position-area", "top"),
        ("position-area", "top center"),
        ("position-area", "bottom span-left"),
        ("position-area", "left span-bottom"),
        ("position-area", "right span-top"),
        ("position-try-fallbacks", "none"),
        ("position-try-fallbacks", "flip-inline"),
        ("position-try-fallbacks", "flip-inline flip-block"),
        ("interest-delay-start", "normal"),
        ("interest-delay-start", "0s"),
        ("interest-delay-end", "250ms"),
        ("nav-up", "auto"),
        ("nav-up", "#next"),
        ("nav-right", "#next"),
        ("nav-down", "#next"),
        ("nav-left", "#next"),
    ] {
        assert!(reads_back(name, text), "`{name}: {text}` must read back");
    }
}

/// A value the typed kinds cannot say reads as nothing, never as a near
/// miss that would write something else.
#[test]
fn values_without_a_typed_form_read_as_nothing() {
    for (name, text) in [
        ("text-decoration-line", "underline overline"),
        ("background-image", "linear-gradient(to top right, red, blue)"),
        ("background-position", "right 10px bottom 5px"),
        ("clip-path", "circle(closest-side)"),
        ("scale", "2 3"),
        ("transition-duration", "1s, 2s"),
        ("transition-property", "all"),
    ] {
        assert!(
            read(name, text).2.is_none(),
            "`{name}: {text}` has no typed form to read as"
        );
    }
}

/// Outline width and offset store pixels and say so with the length kind, so
/// a typed length reaches them under the same bounds the grammar keeps.
#[test]
fn outline_lengths_take_typed_pixels() {
    let px = |value| UiPropertyValue::new(UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(value)));
    let width = descriptor_by_name("outline-width").unwrap();
    let offset = descriptor_by_name("outline-offset").unwrap();
    assert_eq!(
        width.declaration_from_value(&px(3.0), &[]),
        Ok(CssProperty::OutlineWidth(3.0))
    );
    assert_eq!(
        width.declaration_from_value(&px(-1.0), &[]),
        Err(UiValueRefusal::UnsupportedValue)
    );
    assert_eq!(
        offset.declaration_from_value(&px(-4.0), &[]),
        Ok(CssProperty::OutlineOffset(-4.0))
    );
    let percent = UiPropertyValue::new(UiPropertyValueData::LengthPercentage(UiLengthPercentage::percent(10.0)));
    assert_eq!(
        width.declaration_from_value(&percent, &[]),
        Err(UiValueRefusal::UnsupportedValue)
    );
}

/// Every shape reads back as the keyword it was written with. A picture reads
/// as nothing: no typed kind can carry it, and its fallback alone would write
/// a different cursor.
#[test]
fn cursor_shapes_read_back_and_a_picture_does_not() {
    let row = descriptor_by_name("cursor").unwrap();
    for keyword in row.keywords() {
        assert!(reads_back("cursor", keyword), "`cursor: {keyword}`");
    }
    assert!(!reads_back("cursor", "url(\"cursor.png\") 4 4, pointer"));
}
