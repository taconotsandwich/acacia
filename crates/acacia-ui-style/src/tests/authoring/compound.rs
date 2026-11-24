use acacia_ui_api::*;

use crate::property::registry::{UiValueRefusal, descriptor_by_name, longhand_id};

mod tracks;

fn list<T: AbiType>(arena: &mut Vec<u8>, values: &[T]) -> UiSliceRef<T> {
    if values.is_empty() {
        return UiSliceRef::EMPTY;
    }
    let align = T::ABI_ALIGN as usize;
    let start = arena.len().div_ceil(align) * align;
    arena.resize(start + values.len() * T::ABI_SIZE as usize, 0);
    for (value, bytes) in values
        .iter()
        .zip(arena[start..].chunks_exact_mut(T::ABI_SIZE as usize))
    {
        value.abi_write(bytes);
    }
    UiSliceRef::new(start as u32, values.len() as u32)
}

fn equivalent(name: &str, data: UiPropertyValueData, arena: &[u8], authored: &str) {
    let row = descriptor_by_name(name).unwrap();
    let declaration = row
        .declaration_from_value(&UiPropertyValue::new(data), arena)
        .unwrap();
    let parsed = row.parse_value(authored).unwrap();
    assert_eq!(declaration, parsed, "{name}");
    let mut typed_style = crate::ComputedStyle::default();
    let mut authored_style = crate::ComputedStyle::default();
    row.apply(&mut typed_style, &declaration);
    row.apply(&mut authored_style, &parsed);
    assert!(!row.changed(&typed_style, &authored_style));
}

#[test]
fn transforms_and_filters_preserve_order() {
    let mut arena = Vec::new();
    let operations = list(
        &mut arena,
        &[
            UiTransformOp::new(UiTransformOpData::Translate(UiPosition2 {
                x: UiLengthPercentage::px(10.0),
                y: UiLengthPercentage::percent(20.0),
            })),
            UiTransformOp::new(UiTransformOpData::Scale(UiTransformScale {
                x: 2.0,
                y: 3.0,
            })),
            UiTransformOp::new(UiTransformOpData::Rotate(0.5)),
        ],
    );
    equivalent(
        "transform",
        UiPropertyValueData::TransformList(UiTransformList { operations }),
        &arena,
        "translate(10px, 20%) scale(2, 3) rotate(0.5rad)",
    );
    let items = list(
        &mut arena,
        &[
            UiFilterItem::new(UiFilterItemData::Contrast(0.5)),
            UiFilterItem::new(UiFilterItemData::Brightness(2.0)),
            UiFilterItem::new(UiFilterItemData::Blur(UiLengthPercentage::px(3.0))),
        ],
    );
    equivalent(
        "filter",
        UiPropertyValueData::FilterList(UiFilterList { items }),
        &arena,
        "contrast(0.5) brightness(2) blur(3px)",
    );
    let shadow = |color: [f32; 4], current_color: bool| {
        UiFilterItem::new(UiFilterItemData::DropShadow(UiDropShadow {
            offset_x: UiLengthPercentage::px(2.0),
            offset_y: UiLengthPercentage::px(-3.0),
            blur: UiLengthPercentage::px(4.0),
            color,
            current_color: current_color.into(),
        }))
    };
    let items = list(
        &mut arena,
        &[shadow([1.0, 0.0, 0.0, 1.0], false), shadow([0.0; 4], true)],
    );
    equivalent(
        "filter",
        UiPropertyValueData::FilterList(UiFilterList { items }),
        &arena,
        "drop-shadow(2px -3px 4px red) drop-shadow(2px -3px 4px)",
    );
    equivalent(
        "rotate",
        UiPropertyValueData::Angle(UiAngle { radians: 0.5 }),
        &[],
        "0.5rad",
    );
}

#[test]
fn tracks_timing_and_transition_targets_reach_the_cascade() {
    let mut arena = Vec::new();
    let tracks = list(
        &mut arena,
        &[
            UiTrack::length(UiLengthPercentage::px(40.0)),
            UiTrack::fraction(2.0),
            UiTrack::simple(UiTrackKind::MinContent),
        ],
    );
    equivalent(
        "grid-template-columns",
        UiPropertyValueData::TrackList(tracks),
        &arena,
        "40px 2fr min-content",
    );
    let timings = list(
        &mut arena,
        &[
            UiTimingFunction::new(UiTimingFunctionData::EaseIn),
            UiTimingFunction::new(UiTimingFunctionData::Steps(UiSteps {
                count: 4,
                position: UiStepPosition::JumpBoth,
            })),
            UiTimingFunction::new(UiTimingFunctionData::CubicBezier(UiCubicBezier {
                x1: 0.2,
                y1: -0.5,
                x2: 0.7,
                y2: 1.5,
            })),
        ],
    );
    equivalent(
        "transition-timing-function",
        UiPropertyValueData::TimingFunctionList(timings),
        &arena,
        "ease-in, steps(4, jump-both), cubic-bezier(0.2, -0.5, 0.7, 1.5)",
    );
    let properties = list(
        &mut arena,
        &[
            longhand_id("opacity").unwrap(),
            longhand_id("width").unwrap(),
        ],
    );
    equivalent(
        "transition-property",
        UiPropertyValueData::PropertyIdList(properties),
        &arena,
        "opacity, width",
    );
    for property in ["transition-duration", "animation-duration"] {
        equivalent(
            property,
            UiPropertyValueData::Duration(UiDuration { seconds: 0.25 }),
            &[],
            "0.25s",
        );
        assert_eq!(
            descriptor_by_name(property)
                .unwrap()
                .declaration_from_value(
                    &UiPropertyValue::new(UiPropertyValueData::Duration(UiDuration {
                        seconds: -1.0
                    })),
                    &[]
                ),
            Err(UiValueRefusal::UnsupportedValue)
        );
    }
    for property in ["transition-delay", "animation-delay"] {
        equivalent(
            property,
            UiPropertyValueData::Duration(UiDuration { seconds: -0.25 }),
            &[],
            "-0.25s",
        );
    }
    let mut names_arena = b"fade".to_vec();
    let names = list(
        &mut names_arena,
        &[
            UiStringRef {
                offset: 0,
                byte_len: 4,
            },
            UiStringRef::EMPTY,
        ],
    );
    equivalent(
        "animation-name",
        UiPropertyValueData::AnimationNameList(names),
        &names_arena,
        "fade, none",
    );
}

#[test]
fn shadows_gradients_and_clip_shapes_resolve_nested_arena_data() {
    let mut arena = Vec::new();
    let shadows = list(
        &mut arena,
        &[UiShadow {
            offset_x: UiLengthPercentage::px(2.0),
            offset_y: UiLengthPercentage::px(3.0),
            blur: UiLengthPercentage::px(4.0),
            spread: UiLengthPercentage::px(-1.0),
            color: [1.0, 0.0, 0.0, 1.0],
            inset: true.into(),
        }],
    );
    equivalent(
        "box-shadow",
        UiPropertyValueData::ShadowList(shadows),
        &arena,
        "inset 2px 3px 4px -1px red",
    );
    let stops = list(
        &mut arena,
        &[
            UiGradientStop {
                color: [1.0, 0.0, 0.0, 1.0],
                position: UiOptionLengthPercentage::none(),
            },
            UiGradientStop {
                color: [0.0, 0.0, 0.0, 1.0],
                position: UiOptionLengthPercentage::some(UiLengthPercentage::percent(80.0)),
            },
        ],
    );
    equivalent(
        "background-image",
        UiPropertyValueData::Gradient(UiGradient {
            geometry: UiGradientGeometry::new(UiGradientGeometryData::Linear(UiAngle {
                radians: 0.5,
            })),
            stops,
        }),
        &arena,
        "linear-gradient(0.5rad, red, black 80%)",
    );
    let points = list(
        &mut arena,
        &[
            UiPosition2 {
                x: UiLengthPercentage::px(0.0),
                y: UiLengthPercentage::px(0.0),
            },
            UiPosition2 {
                x: UiLengthPercentage::percent(100.0),
                y: UiLengthPercentage::px(0.0),
            },
            UiPosition2 {
                x: UiLengthPercentage::percent(50.0),
                y: UiLengthPercentage::percent(100.0),
            },
        ],
    );
    equivalent(
        "clip-path",
        UiPropertyValueData::ClipPath(UiClipPath::new(UiClipPathData::Polygon(UiClipPolygon {
            points,
            fill_rule: UiFillRule::EvenOdd,
        }))),
        &arena,
        "polygon(evenodd, 0px 0px, 100% 0px, 50% 100%)",
    );
}

fn text_shadow(blur: f32, spread: f32, inset: bool) -> UiShadow {
    UiShadow {
        offset_x: UiLengthPercentage::px(2.0),
        offset_y: UiLengthPercentage::px(3.0),
        blur: UiLengthPercentage::px(blur),
        spread: UiLengthPercentage::px(spread),
        color: [1.0, 0.0, 0.0, 1.0],
        inset: inset.into(),
    }
}

#[test]
fn a_typed_text_shadow_is_one_unspread_shadow_or_none() {
    let mut arena = Vec::new();
    let shadow = list(&mut arena, &[text_shadow(0.0, 0.0, false)]);
    equivalent(
        "text-shadow",
        UiPropertyValueData::ShadowList(shadow),
        &arena,
        "2px 3px red",
    );
    let mut arena = Vec::new();
    let shadow = list(&mut arena, &[text_shadow(4.0, 0.0, false)]);
    equivalent(
        "text-shadow",
        UiPropertyValueData::ShadowList(shadow),
        &arena,
        "2px 3px 4px red",
    );
    equivalent(
        "text-shadow",
        UiPropertyValueData::ShadowList(UiSliceRef::EMPTY),
        &[],
        "none",
    );
    let row = descriptor_by_name("text-shadow").unwrap();
    for refused in [
        vec![text_shadow(-4.0, 0.0, false)],
        vec![text_shadow(0.0, 1.0, false)],
        vec![text_shadow(0.0, 0.0, true)],
        vec![text_shadow(0.0, 0.0, false), text_shadow(0.0, 0.0, false)],
    ] {
        let mut arena = Vec::new();
        let shadows = list(&mut arena, &refused);
        assert_eq!(
            row.declaration_from_value(
                &UiPropertyValue::new(UiPropertyValueData::ShadowList(shadows)),
                &arena
            ),
            Err(UiValueRefusal::UnsupportedValue),
            "{refused:?}"
        );
    }
}

#[test]
fn malformed_compound_payloads_are_refused_before_writing() {
    let row = descriptor_by_name("transform").unwrap();
    for reference in [
        UiSliceRef::new(1, 1),
        UiSliceRef::new(0, u32::MAX),
        UiSliceRef::new(4, 0),
    ] {
        let value = UiPropertyValue::new(UiPropertyValueData::TransformList(UiTransformList {
            operations: reference,
        }));
        assert_eq!(
            row.declaration_from_value(&value, &[0; 64]),
            Err(UiValueRefusal::UnsupportedValue)
        );
    }
    let mut arena = Vec::new();
    let properties = list(&mut arena, &[UiPropertyId::new(u32::MAX)]);
    assert_eq!(
        descriptor_by_name("transition-property")
            .unwrap()
            .declaration_from_value(
                &UiPropertyValue::new(UiPropertyValueData::PropertyIdList(properties)),
                &arena
            ),
        Err(UiValueRefusal::UnsupportedValue)
    );
    let names = list(
        &mut arena,
        &[UiStringRef {
            offset: 512,
            byte_len: 3,
        }],
    );
    assert_eq!(
        descriptor_by_name("animation-name")
            .unwrap()
            .declaration_from_value(
                &UiPropertyValue::new(UiPropertyValueData::AnimationNameList(names)),
                &arena
            ),
        Err(UiValueRefusal::UnsupportedValue)
    );
    let timing = list(
        &mut arena,
        &[UiTimingFunction::new(UiTimingFunctionData::CubicBezier(
            UiCubicBezier {
                x1: 1.5,
                y1: 0.0,
                x2: 0.5,
                y2: 1.0,
            },
        ))],
    );
    assert_eq!(
        descriptor_by_name("animation-timing-function")
            .unwrap()
            .declaration_from_value(
                &UiPropertyValue::new(UiPropertyValueData::TimingFunctionList(timing)),
                &arena
            ),
        Err(UiValueRefusal::UnsupportedValue)
    );
}

#[test]
fn typed_inset_keeps_elliptical_corner_radii() {
    let pair = |x, y| UiPosition2 {
        x: UiLengthPercentage::px(x),
        y: UiLengthPercentage::percent(y),
    };
    equivalent(
        "clip-path",
        UiPropertyValueData::ClipPath(UiClipPath::new(UiClipPathData::Inset(UiClipInset {
            edges: UiEdgeSizes {
                top: UiLengthPercentage::px(2.0),
                right: UiLengthPercentage::px(2.0),
                bottom: UiLengthPercentage::px(2.0),
                left: UiLengthPercentage::px(2.0),
            },
            radii: UiCornerRadii {
                top_left: pair(40.0, 10.0),
                top_right: pair(30.0, 20.0),
                bottom_right: pair(20.0, 25.0),
                bottom_left: pair(10.0, 40.0),
            },
        }))),
        &[],
        "inset(2px round 40px 30px 20px 10px / 10% 20% 25% 40%)",
    );
}
