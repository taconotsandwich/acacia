//! Typed style payload rules.

use crate::abi::{AbiDecodeError, AbiType, AbiUnion};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::geometry::UiElementRect;
use crate::ids::{UiKeywordId, UiPropertyId};
use crate::option::UiOptionLengthPercentage;
use crate::style::{
    UiAngle, UiClipInset, UiClipPath, UiClipPathData, UiCornerRadii, UiDropShadow, UiDuration, UiEase, UiEdgeSizes,
    UiFilterItem, UiFilterItemData, UiFilterList, UiGradient, UiGradientGeometry, UiGradientGeometryData,
    UiGradientRadial, UiGradientStop, UiLengthPercentage, UiLengthPercentageUnit, UiPosition2, UiPropertyValue,
    UiPropertyValueData, UiPropertyValueKind, UiRadialGradientShape, UiRange, UiShadow, UiTrack, UiTrackKind,
    UiTrackRepeat, UiTrackRepeatData, UiTransformList, UiTransformMatrix3d, UiTransformOp, UiTransformOpData,
    UiTransformRotation3d, UiTransformScale, UiTransformScale3d,
};
use crate::value::{UiCollectionKey, UiValue};

fn encoded<T: AbiType>(value: &T) -> Vec<u8> {
    let mut bytes = vec![0u8; T::ABI_SIZE as usize];
    value.abi_write(&mut bytes);
    bytes
}

#[test]
fn a_length_carries_its_unit_and_rejects_non_finite_values() {
    let value = UiLengthPercentage::percent(50.0);
    assert_eq!(value.unit, UiLengthPercentageUnit::Percent);
    assert_eq!(UiLengthPercentage::abi_read(&encoded(&value)), Ok(value));

    let mut bytes = encoded(&value);
    bytes[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(matches!(
        UiLengthPercentage::abi_read(&bytes),
        Err(AbiDecodeError::NonFinite { .. })
    ));
}

#[test]
fn every_property_value_kind_round_trips() {
    let values = [
        UiPropertyValueData::Keyword(UiKeywordId::new(3)),
        UiPropertyValueData::Boolean(crate::abi::UiBool::TRUE),
        UiPropertyValueData::Integer(-4),
        UiPropertyValueData::Number(1.5),
        UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(12.0)),
        UiPropertyValueData::Angle(UiAngle::radians(1.0)),
        UiPropertyValueData::Duration(UiDuration::seconds(0.25)),
        UiPropertyValueData::Color([1.0, 0.0, 0.0, 1.0]),
        UiPropertyValueData::AssetId([9u8; 16]),
        UiPropertyValueData::String(crate::arena::UiStringRef {
            offset: 64,
            byte_len: 4,
        }),
        UiPropertyValueData::Position2(UiPosition2::ZERO),
        UiPropertyValueData::TrackList(UiSliceRef::EMPTY),
        UiPropertyValueData::TransformList(UiTransformList {
            operations: UiSliceRef::EMPTY,
        }),
        UiPropertyValueData::ShadowList(UiSliceRef::EMPTY),
        UiPropertyValueData::Gradient(UiGradient {
            geometry: UiGradientGeometry::new(UiGradientGeometryData::Linear(UiAngle::ZERO)),
            stops: UiSliceRef::new(64, 2),
        }),
        UiPropertyValueData::ClipPath(UiClipPath::new(UiClipPathData::Inset(UiClipInset {
            edges: UiEdgeSizes::ZERO,
            radii: UiCornerRadii::ZERO,
        }))),
        UiPropertyValueData::FilterList(UiFilterList {
            items: UiSliceRef::EMPTY,
        }),
        UiPropertyValueData::TimingFunctionList(UiSliceRef::EMPTY),
        UiPropertyValueData::PropertyIdList(UiSliceRef::<UiPropertyId>::EMPTY),
        UiPropertyValueData::AnimationNameList(UiSliceRef::EMPTY),
        UiPropertyValueData::CollectionKey(UiCollectionKey::integer(7)),
        UiPropertyValueData::CollectionKeyList(UiSliceRef::new(64, 2)),
        UiPropertyValueData::Rect(UiElementRect::empty(1)),
        UiPropertyValueData::Range(UiRange {
            start: 2,
            end: 9,
            class: UiStringRef::EMPTY,
        }),
        UiPropertyValueData::RangeList(UiSliceRef::new(64, 3)),
        UiPropertyValueData::Vec2([1.0, 2.0]),
        UiPropertyValueData::Vec3([1.0, 2.0, 3.0]),
        UiPropertyValueData::Vec4([1.0, 2.0, 3.0, 4.0]),
    ];
    assert_eq!(values.len(), UiPropertyValueKind::ALL.len());
    for data in values {
        let value = UiPropertyValue::new(data);
        assert_eq!(value.data(), Ok(data));
        assert_eq!(UiPropertyValue::abi_read(&encoded(&value)), Ok(value));
    }
}

#[test]
fn the_widest_style_payload_is_the_clip_path() {
    assert_eq!(
        <UiPropertyValue as AbiUnion>::ABI_PAYLOAD_SIZE,
        104,
        "the payload block rounds the widest variant up to its alignment"
    );
    assert_eq!(<UiClipPath as AbiType>::ABI_SIZE, 100);
    assert_eq!(<UiPropertyValue as AbiType>::ABI_SIZE, 112);
}

#[test]
fn a_gradient_needs_at_least_two_stops() {
    let gradient = UiGradient {
        geometry: UiGradientGeometry::new(UiGradientGeometryData::Radial(UiGradientRadial {
            shape: UiRadialGradientShape::Circle,
            position: UiPosition2::ZERO,
        })),
        stops: UiSliceRef::new(64, 1),
    };
    assert!(matches!(
        UiGradient::abi_read(&encoded(&gradient)),
        Err(AbiDecodeError::OutOfRange { field: "stops", .. })
    ));
    let gradient = UiGradient {
        stops: UiSliceRef::new(64, 2),
        ..gradient
    };
    assert!(UiGradient::abi_read(&encoded(&gradient)).is_ok());
}

#[test]
fn a_gradient_stop_may_leave_its_position_absent() {
    let stop = UiGradientStop {
        color: [0.0, 0.0, 0.0, 1.0],
        position: UiOptionLengthPercentage::none(),
    };
    assert_eq!(UiGradientStop::abi_read(&encoded(&stop)), Ok(stop));
    let placed = UiGradientStop {
        position: UiOptionLengthPercentage::some(UiLengthPercentage::percent(25.0)),
        ..stop
    };
    assert_eq!(UiGradientStop::abi_read(&encoded(&placed)), Ok(placed));
}

#[test]
fn a_track_zeroes_the_fields_its_kind_does_not_use() {
    let auto = UiTrack::simple(UiTrackKind::Auto);
    assert!(UiTrack::abi_read(&encoded(&auto)).is_ok());

    let mut dirty = auto;
    dirty.scalar = 1.0;
    assert!(matches!(
        UiTrack::abi_read(&encoded(&dirty)),
        Err(AbiDecodeError::ReservedNotZero { field: "scalar", .. })
    ));

    let mut dirty = auto;
    dirty.value = UiLengthPercentage::px(4.0);
    assert!(matches!(
        UiTrack::abi_read(&encoded(&dirty)),
        Err(AbiDecodeError::ReservedNotZero { field: "value", .. })
    ));

    let mut dirty = auto;
    dirty.repeat = UiTrackRepeat::count(2);
    assert!(matches!(
        UiTrack::abi_read(&encoded(&dirty)),
        Err(AbiDecodeError::ReservedNotZero { field: "repeat", .. })
    ));
}

#[test]
fn a_min_max_track_names_exactly_two_children() {
    let mut track = UiTrack::simple(UiTrackKind::MinMax);
    track.first_child = 4;
    track.child_count = 2;
    assert!(UiTrack::abi_read(&encoded(&track)).is_ok());
    track.child_count = 3;
    assert!(matches!(
        UiTrack::abi_read(&encoded(&track)),
        Err(AbiDecodeError::OutOfRange {
            field: "child_count",
            ..
        })
    ));
}

#[test]
fn a_repeat_track_needs_children_and_a_nonzero_count() {
    let mut track = UiTrack::simple(UiTrackKind::Repeat);
    track.repeat = UiTrackRepeat::count(2);
    assert!(matches!(
        UiTrack::abi_read(&encoded(&track)),
        Err(AbiDecodeError::OutOfRange {
            field: "child_count",
            ..
        })
    ));
    track.first_child = 1;
    track.child_count = 2;
    assert!(UiTrack::abi_read(&encoded(&track)).is_ok());

    track.repeat = UiTrackRepeat::count(0);
    assert!(matches!(
        UiTrack::abi_read(&encoded(&track)),
        Err(AbiDecodeError::OutOfRange { field: "repeat", .. })
    ));

    track.repeat = UiTrackRepeat::new(UiTrackRepeatData::AutoFill);
    assert!(UiTrack::abi_read(&encoded(&track)).is_ok());
}

#[test]
fn transforms_filters_and_timings_round_trip() {
    for data in [
        UiTransformOpData::Translate(UiPosition2::new(
            UiLengthPercentage::px(4.0),
            UiLengthPercentage::percent(10.0),
        )),
        UiTransformOpData::Scale(UiTransformScale { x: 2.0, y: 0.5 }),
        UiTransformOpData::Rotate(1.5),
        UiTransformOpData::TranslateZ(-30.0),
        UiTransformOpData::Scale3d(UiTransformScale3d {
            x: 2.0,
            y: 0.5,
            z: -1.0,
        }),
        UiTransformOpData::Rotate3d(UiTransformRotation3d {
            x: 0.0,
            y: 1.0,
            z: 0.0,
            radians: 0.75,
        }),
        UiTransformOpData::Perspective(400.0),
        UiTransformOpData::Matrix3d(UiTransformMatrix3d {
            column0: [1.0, 0.0, 0.0, 0.0],
            column1: [0.0, 1.0, 0.0, 0.0],
            column2: [0.0, 0.0, 1.0, -0.0025],
            column3: [10.0, 20.0, 0.0, 1.0],
        }),
    ] {
        let op = UiTransformOp::new(data);
        assert_eq!(UiTransformOp::abi_read(&encoded(&op)), Ok(op));
    }

    for data in [
        UiFilterItemData::Blur(UiLengthPercentage::px(2.0)),
        UiFilterItemData::Brightness(1.2),
        UiFilterItemData::Saturate(0.5),
        UiFilterItemData::DropShadow(UiDropShadow {
            offset_x: UiLengthPercentage::px(2.0),
            offset_y: UiLengthPercentage::px(-3.0),
            blur: UiLengthPercentage::px(4.0),
            color: [1.0, 0.0, 0.0, 0.5],
            current_color: crate::abi::UiBool::FALSE,
        }),
    ] {
        let item = UiFilterItem::new(data);
        assert_eq!(UiFilterItem::abi_read(&encoded(&item)), Ok(item));
    }

    for ease in [
        acacia_curve::Ease::Linear,
        acacia_curve::Ease::EASE_IN_OUT,
        acacia_curve::Ease::CubicBezier {
            x1: 0.0,
            y1: 0.0,
            x2: 1.0,
            y2: 1.0,
        },
        acacia_curve::Ease::Steps {
            count: 3,
            position: acacia_curve::StepPosition::JumpBoth,
        },
    ] {
        let timing = UiEase::from(ease);
        assert_eq!(UiEase::abi_read(&encoded(&timing)), Ok(timing));
    }
}

#[test]
fn a_stepped_curve_needs_at_least_one_step() {
    let ease = UiEase {
        tag: 35,
        a: 0,
        b: acacia_curve::StepPosition::JumpStart as u32,
        c: 0,
        d: 0,
    };
    assert!(matches!(
        UiEase::abi_read(&encoded(&ease)),
        Err(AbiDecodeError::OutOfRange { field: "tag", .. })
    ));
}

#[test]
fn a_shadow_keeps_its_physical_field_order() {
    let shadow = UiShadow {
        offset_x: UiLengthPercentage::px(1.0),
        offset_y: UiLengthPercentage::px(2.0),
        blur: UiLengthPercentage::px(3.0),
        spread: UiLengthPercentage::px(4.0),
        color: [0.0, 0.0, 0.0, 0.5],
        inset: crate::abi::UiBool::TRUE,
    };
    let names: Vec<&str> = <UiShadow as crate::abi::AbiRecord>::ABI_FIELDS
        .iter()
        .map(|field| field.name)
        .collect();
    assert_eq!(names, vec!["offset_x", "offset_y", "blur", "spread", "color", "inset"]);
    assert_eq!(UiShadow::abi_read(&encoded(&shadow)), Ok(shadow));
}

#[test]
fn the_kinds_a_value_gained_keep_the_numbers_they_were_appended_at() {
    use UiPropertyValueKind as K;
    assert_eq!(K::AnimationNameList as u32, 19, "the last style kind");
    assert_eq!(K::CollectionKey as u32, 20);
    assert_eq!(K::CollectionKeyList as u32, 21);
    assert_eq!(K::Rect as u32, 22);
    assert_eq!(K::Range as u32, 23);
    assert_eq!(K::RangeList as u32, 24);
    assert_eq!(K::Vec2 as u32, 25);
    assert_eq!(K::Vec3 as u32, 26);
    assert_eq!(K::Vec4 as u32, 27);
}

#[test]
fn every_scalar_becomes_the_property_value_that_says_the_same_and_back() {
    let text = UiStringRef {
        offset: 64,
        byte_len: 5,
    };
    let scalars = [
        (UiValue::boolean(true), UiPropertyValueKind::Boolean),
        (UiValue::integer(-3), UiPropertyValueKind::Integer),
        (UiValue::number(0.5), UiPropertyValueKind::Number),
        (UiValue::text(text), UiPropertyValueKind::String),
        (UiValue::color([0.0, 1.0, 0.0, 1.0]), UiPropertyValueKind::Color),
        (UiValue::asset([4u8; 16]), UiPropertyValueKind::AssetId),
        (UiValue::vec2([0.25, 0.75]), UiPropertyValueKind::Vec2),
        (UiValue::vec3([0.1, 0.2, 0.3]), UiPropertyValueKind::Vec3),
        (UiValue::vec4([1.0, 2.0, 3.0, 4.0]), UiPropertyValueKind::Vec4),
        (
            UiValue::new(crate::value::UiValueData::CollectionKey(UiCollectionKey::integer(9))),
            UiPropertyValueKind::CollectionKey,
        ),
        (
            UiValue::new(crate::value::UiValueData::CollectionKeys(UiSliceRef::new(64, 2))),
            UiPropertyValueKind::CollectionKeyList,
        ),
    ];
    for (scalar, kind) in scalars {
        let value = UiPropertyValue::from_value(scalar).expect("a scalar that holds a value");
        assert_eq!(value.kind(), kind);
        assert_eq!(value.to_value(), Some(scalar));
    }
}

#[test]
fn the_empty_scalar_and_a_structured_value_have_no_counterpart() {
    assert_eq!(UiPropertyValue::from_value(UiValue::none()), None);
    let structured = [
        UiPropertyValueData::Keyword(UiKeywordId::new(3)),
        UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(1.0)),
        UiPropertyValueData::Rect(UiElementRect::empty(1)),
        UiPropertyValueData::RangeList(UiSliceRef::EMPTY),
    ];
    for data in structured {
        assert_eq!(UiPropertyValue::new(data).to_value(), None);
    }
}

#[test]
fn ui_values_project_onto_canonical_acacia_value_shapes() {
    use acacia_value::{Length, Value, ValueShape};

    let mut arena = b"helloalpha".to_vec();
    let hello = UiStringRef { offset: 0, byte_len: 5 };
    let alpha = UiStringRef { offset: 5, byte_len: 5 };
    let prop_offset = arena.len() as u32;
    arena.extend_from_slice(&42u32.to_le_bytes());

    let scalar = UiValue::text(hello);
    assert_eq!(scalar.value_shape(), Some(ValueShape::String));
    assert_eq!(
        scalar.to_canonical_value(&arena),
        Some(Value::String("hello".to_owned()))
    );
    assert_eq!(UiValue::none().value_shape(), None);
    assert_eq!(UiValue::none().to_canonical_value(&arena), None);
    assert_eq!(
        UiValue::color([0.1, 0.2, 0.3, 1.0]).value_shape(),
        Some(ValueShape::Color)
    );
    assert_eq!(
        UiValue::vec2([0.5, 1.5]).to_canonical_value(&arena),
        Some(Value::Vec2(glam::Vec2::new(0.5, 1.5)))
    );
    assert_eq!(UiValue::vec3([0.5, 1.5, 2.5]).value_shape(), Some(ValueShape::Vec3));
    assert_eq!(
        UiPropertyValue::new(UiPropertyValueData::Vec4([1.0, 2.0, 3.0, 4.0])).to_canonical_value(&arena),
        Some(Value::Vec4(glam::Vec4::new(1.0, 2.0, 3.0, 4.0)))
    );

    let text_key = UiValue::new(crate::value::UiValueData::CollectionKey(UiCollectionKey::text(alpha)));
    assert_eq!(text_key.value_shape(), Some(ValueShape::String));
    assert_eq!(
        text_key.to_canonical_value(&arena),
        Some(Value::String("alpha".to_owned()))
    );

    let px = UiLengthPercentage::px(12.5);
    assert_eq!(px.to_value_length(), Some(Length::px(12.5)));
    assert_eq!(
        UiLengthPercentage::from_value_length(Length::percent(40.0)),
        UiLengthPercentage::percent(40.0)
    );
    let em = UiLengthPercentage {
        value: 2.0,
        unit: UiLengthPercentageUnit::Em,
    };
    assert_eq!(em.to_value_length(), None);

    let prop_px = UiPropertyValue::new(UiPropertyValueData::LengthPercentage(px));
    assert_eq!(prop_px.value_shape(), Some(ValueShape::Length));
    assert_eq!(
        prop_px.to_canonical_value(&arena),
        Some(Value::Length(Length::px(12.5)))
    );
    assert_eq!(
        UiPropertyValue::new(UiPropertyValueData::LengthPercentage(em)).value_shape(),
        None
    );

    let prop_ids = UiPropertyValue::new(UiPropertyValueData::PropertyIdList(UiSliceRef::new(prop_offset, 1)));
    assert_eq!(prop_ids.value_shape(), Some(ValueShape::List));
    assert_eq!(
        prop_ids.to_canonical_value(&arena),
        Some(Value::List(vec![Value::Id(42)]))
    );
    assert_eq!(
        UiPropertyValue::new(UiPropertyValueData::Rect(UiElementRect::empty(1))).value_shape(),
        None
    );
}

#[test]
fn a_list_projects_every_element_in_its_order() {
    use acacia_value::Value;

    let mut arena = Vec::new();
    for id in [42u32, 43, 44] {
        arena.extend_from_slice(&id.to_le_bytes());
    }
    let ids = UiPropertyValue::new(UiPropertyValueData::PropertyIdList(UiSliceRef::new(0, 3)));
    assert_eq!(
        ids.to_canonical_value(&arena),
        Some(Value::List(vec![Value::Id(42), Value::Id(43), Value::Id(44)]))
    );
}

#[test]
fn a_percentage_projects_onto_the_canonical_percentage() {
    use acacia_value::{Length, Value};

    let half = UiLengthPercentage::percent(50.0);
    assert_eq!(half.to_value_length(), Some(Length::percent(50.0)));
    assert_eq!(
        UiPropertyValue::new(UiPropertyValueData::LengthPercentage(half)).to_canonical_value(&[]),
        Some(Value::Length(Length::percent(50.0)))
    );
}

#[test]
fn the_composite_shader_knows_a_blend_mode_by_its_place_in_the_list() {
    use crate::style::UiBlendMode as B;

    let modes = [
        B::Normal,
        B::Multiply,
        B::Screen,
        B::Overlay,
        B::Darken,
        B::Lighten,
        B::ColorDodge,
        B::ColorBurn,
        B::HardLight,
        B::SoftLight,
        B::Difference,
        B::Exclusion,
        B::Hue,
        B::Saturation,
        B::Color,
        B::Luminosity,
        B::PlusLighter,
    ];
    for (place, mode) in modes.into_iter().enumerate() {
        assert_eq!(mode.shader_code(), place as f32, "{mode:?}");
    }
}
