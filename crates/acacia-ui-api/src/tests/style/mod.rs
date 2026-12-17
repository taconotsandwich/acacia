//! Typed style payload rules.

use crate::abi::{AbiDecodeError, AbiType, AbiUnion};
use crate::arena::{UISliceRef, UIStringRef};
use crate::geometry::UIElementRect;
use crate::ids::{UIKeywordId, UIPropertyId};
use crate::option::UIOptionLengthPercentage;
use crate::style::{
    UIAngle, UIClipInset, UIClipPath, UIClipPathData, UICornerRadii, UIDropShadow, UIDuration, UIEase, UIEdgeSizes,
    UIFilterItem, UIFilterItemData, UIFilterList, UIGradient, UIGradientGeometry, UIGradientGeometryData,
    UIGradientRadial, UIGradientStop, UILengthPercentage, UILengthPercentageUnit, UIPosition2, UIPropertyValue,
    UIPropertyValueData, UIPropertyValueKind, UIRadialGradientShape, UIShadow, UITextRange, UITrack, UITrackKind,
    UITrackRepeat, UITrackRepeatData, UITransformList, UITransformMatrix3d, UITransformOp, UITransformOpData,
    UITransformRotation3d, UITransformScale, UITransformScale3d,
};
use crate::value::{UICollectionKey, UIValue};

fn encoded<T: AbiType>(value: &T) -> Vec<u8> {
    let mut bytes = vec![0u8; T::ABI_SIZE as usize];
    value.abi_write(&mut bytes);
    bytes
}

#[test]
fn a_length_carries_its_unit_and_rejects_non_finite_values() {
    let value = UILengthPercentage::percent(50.0);
    assert_eq!(value.unit, UILengthPercentageUnit::Percent);
    assert_eq!(UILengthPercentage::abi_read(&encoded(&value)), Ok(value));

    let mut bytes = encoded(&value);
    bytes[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(matches!(
        UILengthPercentage::abi_read(&bytes),
        Err(AbiDecodeError::NonFinite { .. })
    ));
}

#[test]
fn every_property_value_kind_round_trips() {
    let values = [
        UIPropertyValueData::Keyword(UIKeywordId::new(3)),
        UIPropertyValueData::Boolean(crate::abi::UIBool::TRUE),
        UIPropertyValueData::Integer(-4),
        UIPropertyValueData::Number(1.5),
        UIPropertyValueData::LengthPercentage(UILengthPercentage::px(12.0)),
        UIPropertyValueData::Angle(UIAngle::radians(1.0)),
        UIPropertyValueData::Duration(UIDuration::seconds(0.25)),
        UIPropertyValueData::Color([1.0, 0.0, 0.0, 1.0]),
        UIPropertyValueData::AssetId([9u8; 16]),
        UIPropertyValueData::String(crate::arena::UIStringRef {
            offset: 64,
            byte_len: 4,
        }),
        UIPropertyValueData::Position2(UIPosition2::ZERO),
        UIPropertyValueData::TrackList(UISliceRef::EMPTY),
        UIPropertyValueData::TransformList(UITransformList {
            operations: UISliceRef::EMPTY,
        }),
        UIPropertyValueData::ShadowList(UISliceRef::EMPTY),
        UIPropertyValueData::Gradient(UIGradient {
            geometry: UIGradientGeometry::new(UIGradientGeometryData::Linear(UIAngle::ZERO)),
            stops: UISliceRef::new(64, 2),
        }),
        UIPropertyValueData::ClipPath(UIClipPath::new(UIClipPathData::Inset(UIClipInset {
            edges: UIEdgeSizes::ZERO,
            radii: UICornerRadii::ZERO,
        }))),
        UIPropertyValueData::FilterList(UIFilterList {
            items: UISliceRef::EMPTY,
        }),
        UIPropertyValueData::TimingFunctionList(UISliceRef::EMPTY),
        UIPropertyValueData::PropertyIdList(UISliceRef::<UIPropertyId>::EMPTY),
        UIPropertyValueData::AnimationNameList(UISliceRef::EMPTY),
        UIPropertyValueData::CollectionKey(UICollectionKey::integer(7)),
        UIPropertyValueData::CollectionKeyList(UISliceRef::new(64, 2)),
        UIPropertyValueData::Rect(UIElementRect::empty(1)),
        UIPropertyValueData::Range(UITextRange {
            start: 2,
            end: 9,
            class: UIStringRef::EMPTY,
        }),
        UIPropertyValueData::RangeList(UISliceRef::new(64, 3)),
        UIPropertyValueData::Vec2([1.0, 2.0]),
        UIPropertyValueData::Vec3([1.0, 2.0, 3.0]),
        UIPropertyValueData::Vec4([1.0, 2.0, 3.0, 4.0]),
    ];
    assert_eq!(values.len(), UIPropertyValueKind::ALL.len());
    for data in values {
        let value = UIPropertyValue::new(data);
        assert_eq!(value.data(), Ok(data));
        assert_eq!(UIPropertyValue::abi_read(&encoded(&value)), Ok(value));
    }
}

#[test]
fn the_widest_style_payload_is_the_clip_path() {
    assert_eq!(
        <UIPropertyValue as AbiUnion>::ABI_PAYLOAD_SIZE,
        104,
        "the payload block rounds the widest variant up to its alignment"
    );
    assert_eq!(<UIClipPath as AbiType>::ABI_SIZE, 100);
    assert_eq!(<UIPropertyValue as AbiType>::ABI_SIZE, 112);
}

#[test]
fn a_gradient_needs_at_least_two_stops() {
    let gradient = UIGradient {
        geometry: UIGradientGeometry::new(UIGradientGeometryData::Radial(UIGradientRadial {
            shape: UIRadialGradientShape::Circle,
            position: UIPosition2::ZERO,
        })),
        stops: UISliceRef::new(64, 1),
    };
    assert!(matches!(
        UIGradient::abi_read(&encoded(&gradient)),
        Err(AbiDecodeError::OutOfRange { field: "stops", .. })
    ));
    let gradient = UIGradient {
        stops: UISliceRef::new(64, 2),
        ..gradient
    };
    assert!(UIGradient::abi_read(&encoded(&gradient)).is_ok());
}

#[test]
fn a_gradient_stop_may_leave_its_position_absent() {
    let stop = UIGradientStop {
        color: [0.0, 0.0, 0.0, 1.0],
        position: UIOptionLengthPercentage::none(),
    };
    assert_eq!(UIGradientStop::abi_read(&encoded(&stop)), Ok(stop));
    let placed = UIGradientStop {
        position: UIOptionLengthPercentage::some(UILengthPercentage::percent(25.0)),
        ..stop
    };
    assert_eq!(UIGradientStop::abi_read(&encoded(&placed)), Ok(placed));
}

#[test]
fn a_track_zeroes_the_fields_its_kind_does_not_use() {
    let auto = UITrack::simple(UITrackKind::Auto);
    assert!(UITrack::abi_read(&encoded(&auto)).is_ok());

    let mut dirty = auto;
    dirty.scalar = 1.0;
    assert!(matches!(
        UITrack::abi_read(&encoded(&dirty)),
        Err(AbiDecodeError::ReservedNotZero { field: "scalar", .. })
    ));

    let mut dirty = auto;
    dirty.value = UILengthPercentage::px(4.0);
    assert!(matches!(
        UITrack::abi_read(&encoded(&dirty)),
        Err(AbiDecodeError::ReservedNotZero { field: "value", .. })
    ));

    let mut dirty = auto;
    dirty.repeat = UITrackRepeat::count(2);
    assert!(matches!(
        UITrack::abi_read(&encoded(&dirty)),
        Err(AbiDecodeError::ReservedNotZero { field: "repeat", .. })
    ));
}

#[test]
fn a_min_max_track_names_exactly_two_children() {
    let mut track = UITrack::simple(UITrackKind::MinMax);
    track.first_child = 4;
    track.child_count = 2;
    assert!(UITrack::abi_read(&encoded(&track)).is_ok());
    track.child_count = 3;
    assert!(matches!(
        UITrack::abi_read(&encoded(&track)),
        Err(AbiDecodeError::OutOfRange {
            field: "child_count",
            ..
        })
    ));
}

#[test]
fn a_repeat_track_needs_children_and_a_nonzero_count() {
    let mut track = UITrack::simple(UITrackKind::Repeat);
    track.repeat = UITrackRepeat::count(2);
    assert!(matches!(
        UITrack::abi_read(&encoded(&track)),
        Err(AbiDecodeError::OutOfRange {
            field: "child_count",
            ..
        })
    ));
    track.first_child = 1;
    track.child_count = 2;
    assert!(UITrack::abi_read(&encoded(&track)).is_ok());

    track.repeat = UITrackRepeat::count(0);
    assert!(matches!(
        UITrack::abi_read(&encoded(&track)),
        Err(AbiDecodeError::OutOfRange { field: "repeat", .. })
    ));

    track.repeat = UITrackRepeat::new(UITrackRepeatData::AutoFill);
    assert!(UITrack::abi_read(&encoded(&track)).is_ok());
}

#[test]
fn transforms_filters_and_timings_round_trip() {
    for data in [
        UITransformOpData::Translate(UIPosition2::new(
            UILengthPercentage::px(4.0),
            UILengthPercentage::percent(10.0),
        )),
        UITransformOpData::Scale(UITransformScale { x: 2.0, y: 0.5 }),
        UITransformOpData::Rotate(1.5),
        UITransformOpData::TranslateZ(-30.0),
        UITransformOpData::Scale3d(UITransformScale3d {
            x: 2.0,
            y: 0.5,
            z: -1.0,
        }),
        UITransformOpData::Rotate3d(UITransformRotation3d {
            x: 0.0,
            y: 1.0,
            z: 0.0,
            radians: 0.75,
        }),
        UITransformOpData::Perspective(400.0),
        UITransformOpData::Matrix3d(UITransformMatrix3d {
            column0: [1.0, 0.0, 0.0, 0.0],
            column1: [0.0, 1.0, 0.0, 0.0],
            column2: [0.0, 0.0, 1.0, -0.0025],
            column3: [10.0, 20.0, 0.0, 1.0],
        }),
    ] {
        let op = UITransformOp::new(data);
        assert_eq!(UITransformOp::abi_read(&encoded(&op)), Ok(op));
    }

    for data in [
        UIFilterItemData::Blur(UILengthPercentage::px(2.0)),
        UIFilterItemData::Brightness(1.2),
        UIFilterItemData::Saturate(0.5),
        UIFilterItemData::DropShadow(UIDropShadow {
            offset_x: UILengthPercentage::px(2.0),
            offset_y: UILengthPercentage::px(-3.0),
            blur: UILengthPercentage::px(4.0),
            color: [1.0, 0.0, 0.0, 0.5],
            current_color: crate::abi::UIBool::FALSE,
        }),
    ] {
        let item = UIFilterItem::new(data);
        assert_eq!(UIFilterItem::abi_read(&encoded(&item)), Ok(item));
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
        let timing = UIEase::from(ease);
        assert_eq!(UIEase::abi_read(&encoded(&timing)), Ok(timing));
    }
}

#[test]
fn a_stepped_curve_needs_at_least_one_step() {
    let ease = UIEase {
        tag: 35,
        a: 0,
        b: acacia_curve::StepPosition::JumpStart as u32,
        c: 0,
        d: 0,
    };
    assert!(matches!(
        UIEase::abi_read(&encoded(&ease)),
        Err(AbiDecodeError::OutOfRange { field: "tag", .. })
    ));
}

#[test]
fn a_shadow_keeps_its_physical_field_order() {
    let shadow = UIShadow {
        offset_x: UILengthPercentage::px(1.0),
        offset_y: UILengthPercentage::px(2.0),
        blur: UILengthPercentage::px(3.0),
        spread: UILengthPercentage::px(4.0),
        color: [0.0, 0.0, 0.0, 0.5],
        inset: crate::abi::UIBool::TRUE,
    };
    let names: Vec<&str> = <UIShadow as crate::abi::AbiRecord>::ABI_FIELDS
        .iter()
        .map(|field| field.name)
        .collect();
    assert_eq!(names, vec!["offset_x", "offset_y", "blur", "spread", "color", "inset"]);
    assert_eq!(UIShadow::abi_read(&encoded(&shadow)), Ok(shadow));
}

#[test]
fn the_kinds_a_value_gained_keep_the_numbers_they_were_appended_at() {
    use UIPropertyValueKind as K;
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
    let text = UIStringRef {
        offset: 64,
        byte_len: 5,
    };
    let scalars = [
        (UIValue::boolean(true), UIPropertyValueKind::Boolean),
        (UIValue::integer(-3), UIPropertyValueKind::Integer),
        (UIValue::number(0.5), UIPropertyValueKind::Number),
        (UIValue::text(text), UIPropertyValueKind::String),
        (UIValue::color([0.0, 1.0, 0.0, 1.0]), UIPropertyValueKind::Color),
        (UIValue::asset([4u8; 16]), UIPropertyValueKind::AssetId),
        (UIValue::vec2([0.25, 0.75]), UIPropertyValueKind::Vec2),
        (UIValue::vec3([0.1, 0.2, 0.3]), UIPropertyValueKind::Vec3),
        (UIValue::vec4([1.0, 2.0, 3.0, 4.0]), UIPropertyValueKind::Vec4),
        (
            UIValue::new(crate::value::UIValueData::CollectionKey(UICollectionKey::integer(9))),
            UIPropertyValueKind::CollectionKey,
        ),
        (
            UIValue::new(crate::value::UIValueData::CollectionKeys(UISliceRef::new(64, 2))),
            UIPropertyValueKind::CollectionKeyList,
        ),
    ];
    for (scalar, kind) in scalars {
        let value = UIPropertyValue::from_value(scalar).expect("a scalar that holds a value");
        assert_eq!(value.kind(), kind);
        assert_eq!(value.to_value(), Some(scalar));
    }
}

#[test]
fn the_empty_scalar_and_a_structured_value_have_no_counterpart() {
    assert_eq!(UIPropertyValue::from_value(UIValue::none()), None);
    let structured = [
        UIPropertyValueData::Keyword(UIKeywordId::new(3)),
        UIPropertyValueData::LengthPercentage(UILengthPercentage::px(1.0)),
        UIPropertyValueData::Rect(UIElementRect::empty(1)),
        UIPropertyValueData::RangeList(UISliceRef::EMPTY),
    ];
    for data in structured {
        assert_eq!(UIPropertyValue::new(data).to_value(), None);
    }
}

#[test]
fn ui_values_project_onto_canonical_acacia_value_shapes() {
    use acacia_value::{Length, Value, ValueShape};

    let mut arena = b"helloalpha".to_vec();
    let hello = UIStringRef { offset: 0, byte_len: 5 };
    let alpha = UIStringRef { offset: 5, byte_len: 5 };
    let prop_offset = arena.len() as u32;
    arena.extend_from_slice(&42u32.to_le_bytes());

    let scalar = UIValue::text(hello);
    assert_eq!(scalar.value_shape(), Some(ValueShape::String));
    assert_eq!(
        scalar.to_canonical_value(&arena),
        Some(Value::String("hello".to_owned()))
    );
    assert_eq!(UIValue::none().value_shape(), None);
    assert_eq!(UIValue::none().to_canonical_value(&arena), None);
    assert_eq!(
        UIValue::color([0.1, 0.2, 0.3, 1.0]).value_shape(),
        Some(ValueShape::Color)
    );
    assert_eq!(
        UIValue::vec2([0.5, 1.5]).to_canonical_value(&arena),
        Some(Value::Vec2(glam::Vec2::new(0.5, 1.5)))
    );
    assert_eq!(UIValue::vec3([0.5, 1.5, 2.5]).value_shape(), Some(ValueShape::Vec3));
    assert_eq!(
        UIPropertyValue::new(UIPropertyValueData::Vec4([1.0, 2.0, 3.0, 4.0])).to_canonical_value(&arena),
        Some(Value::Vec4(glam::Vec4::new(1.0, 2.0, 3.0, 4.0)))
    );

    let text_key = UIValue::new(crate::value::UIValueData::CollectionKey(UICollectionKey::text(alpha)));
    assert_eq!(text_key.value_shape(), Some(ValueShape::String));
    assert_eq!(
        text_key.to_canonical_value(&arena),
        Some(Value::String("alpha".to_owned()))
    );

    let px = UILengthPercentage::px(12.5);
    assert_eq!(px.to_value_length(), Some(Length::px(12.5)));
    assert_eq!(
        UILengthPercentage::from_value_length(Length::percent(40.0)),
        UILengthPercentage::percent(40.0)
    );
    let em = UILengthPercentage {
        value: 2.0,
        unit: UILengthPercentageUnit::Em,
    };
    assert_eq!(em.to_value_length(), None);

    let prop_px = UIPropertyValue::new(UIPropertyValueData::LengthPercentage(px));
    assert_eq!(prop_px.value_shape(), Some(ValueShape::Length));
    assert_eq!(
        prop_px.to_canonical_value(&arena),
        Some(Value::Length(Length::px(12.5)))
    );
    assert_eq!(
        UIPropertyValue::new(UIPropertyValueData::LengthPercentage(em)).value_shape(),
        None
    );

    let prop_ids = UIPropertyValue::new(UIPropertyValueData::PropertyIdList(UISliceRef::new(prop_offset, 1)));
    assert_eq!(prop_ids.value_shape(), Some(ValueShape::List));
    assert_eq!(
        prop_ids.to_canonical_value(&arena),
        Some(Value::List(vec![Value::Id(42)]))
    );
    assert_eq!(
        UIPropertyValue::new(UIPropertyValueData::Rect(UIElementRect::empty(1))).value_shape(),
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
    let ids = UIPropertyValue::new(UIPropertyValueData::PropertyIdList(UISliceRef::new(0, 3)));
    assert_eq!(
        ids.to_canonical_value(&arena),
        Some(Value::List(vec![Value::Id(42), Value::Id(43), Value::Id(44)]))
    );
}

#[test]
fn a_percentage_projects_onto_the_canonical_percentage() {
    use acacia_value::{Length, Value};

    let half = UILengthPercentage::percent(50.0);
    assert_eq!(half.to_value_length(), Some(Length::percent(50.0)));
    assert_eq!(
        UIPropertyValue::new(UIPropertyValueData::LengthPercentage(half)).to_canonical_value(&[]),
        Some(Value::Length(Length::percent(50.0)))
    );
}

#[test]
fn the_composite_shader_knows_a_blend_mode_by_its_place_in_the_list() {
    use crate::style::UIBlendMode as B;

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
