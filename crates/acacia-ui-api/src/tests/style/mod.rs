//! Typed style payload rules.

use crate::abi::{AbiError, AbiType, AbiUnion};
use crate::arena::UiSliceRef;
use crate::ids::{UiKeywordId, UiPropertyId};
use crate::option::UiOptionLengthPercentage;
use crate::style::{
    UiAngle, UiClipInset, UiClipPath, UiClipPathData, UiCornerRadii, UiCubicBezier, UiDuration,
    UiEdgeSizes, UiFilterItem, UiFilterItemData, UiFilterList, UiGradient, UiGradientGeometry,
    UiGradientGeometryData, UiGradientRadial, UiGradientStop, UiLengthPercentage,
    UiLengthPercentageUnit, UiPosition2, UiRadialGradientShape, UiShadow, UiStepPosition, UiSteps,
    UiStyleValue, UiStyleValueData, UiStyleValueKind, UiTimingFunction, UiTimingFunctionData,
    UiTrack, UiTrackKind, UiTrackRepeat, UiTrackRepeatData, UiTransformList, UiTransformOp,
    UiTransformOpData, UiTransformScale,
};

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
        Err(AbiError::NonFinite { .. })
    ));
}

#[test]
fn every_style_value_kind_round_trips() {
    let values = [
        UiStyleValueData::Keyword(UiKeywordId::new(3)),
        UiStyleValueData::Boolean(crate::abi::UiBool::TRUE),
        UiStyleValueData::Integer(-4),
        UiStyleValueData::Number(1.5),
        UiStyleValueData::LengthPercentage(UiLengthPercentage::px(12.0)),
        UiStyleValueData::Angle(UiAngle::radians(1.0)),
        UiStyleValueData::Duration(UiDuration::seconds(0.25)),
        UiStyleValueData::Color([1.0, 0.0, 0.0, 1.0]),
        UiStyleValueData::AssetId([9u8; 16]),
        UiStyleValueData::String(crate::arena::UiStringRef {
            offset: 64,
            byte_len: 4,
        }),
        UiStyleValueData::Position2(UiPosition2::ZERO),
        UiStyleValueData::TrackList(UiSliceRef::EMPTY),
        UiStyleValueData::TransformList(UiTransformList {
            operations: UiSliceRef::EMPTY,
        }),
        UiStyleValueData::ShadowList(UiSliceRef::EMPTY),
        UiStyleValueData::Gradient(UiGradient {
            geometry: UiGradientGeometry::new(UiGradientGeometryData::Linear(UiAngle::ZERO)),
            stops: UiSliceRef::new(64, 2),
        }),
        UiStyleValueData::ClipPath(UiClipPath::new(UiClipPathData::Inset(UiClipInset {
            edges: UiEdgeSizes::ZERO,
            radii: UiCornerRadii::ZERO,
        }))),
        UiStyleValueData::FilterList(UiFilterList {
            items: UiSliceRef::EMPTY,
        }),
        UiStyleValueData::TimingFunctionList(UiSliceRef::EMPTY),
        UiStyleValueData::PropertyIdList(UiSliceRef::<UiPropertyId>::EMPTY),
        UiStyleValueData::AnimationNameList(UiSliceRef::EMPTY),
    ];
    assert_eq!(values.len(), UiStyleValueKind::ALL.len());
    for data in values {
        let value = UiStyleValue::new(data);
        assert_eq!(value.data(), Ok(data));
        assert_eq!(UiStyleValue::abi_read(&encoded(&value)), Ok(value));
    }
}

#[test]
fn the_widest_style_payload_is_the_clip_path() {
    assert_eq!(
        <UiStyleValue as AbiUnion>::ABI_PAYLOAD_SIZE,
        104,
        "the payload block rounds the widest variant up to its alignment"
    );
    assert_eq!(<UiClipPath as AbiType>::ABI_SIZE, 100);
    assert_eq!(<UiStyleValue as AbiType>::ABI_SIZE, 112);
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
        Err(AbiError::OutOfRange { field: "stops", .. })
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
        Err(AbiError::ReservedNotZero {
            field: "scalar",
            ..
        })
    ));

    let mut dirty = auto;
    dirty.value = UiLengthPercentage::px(4.0);
    assert!(matches!(
        UiTrack::abi_read(&encoded(&dirty)),
        Err(AbiError::ReservedNotZero { field: "value", .. })
    ));

    let mut dirty = auto;
    dirty.repeat = UiTrackRepeat::count(2);
    assert!(matches!(
        UiTrack::abi_read(&encoded(&dirty)),
        Err(AbiError::ReservedNotZero {
            field: "repeat",
            ..
        })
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
        Err(AbiError::OutOfRange {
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
        Err(AbiError::OutOfRange {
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
        Err(AbiError::OutOfRange {
            field: "repeat",
            ..
        })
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
    ] {
        let op = UiTransformOp::new(data);
        assert_eq!(UiTransformOp::abi_read(&encoded(&op)), Ok(op));
    }

    for data in [
        UiFilterItemData::Blur(UiLengthPercentage::px(2.0)),
        UiFilterItemData::Brightness(1.2),
        UiFilterItemData::Saturate(0.5),
    ] {
        let item = UiFilterItem::new(data);
        assert_eq!(UiFilterItem::abi_read(&encoded(&item)), Ok(item));
    }

    for data in [
        UiTimingFunctionData::Linear,
        UiTimingFunctionData::EaseInOut,
        UiTimingFunctionData::CubicBezier(UiCubicBezier {
            x1: 0.0,
            y1: 0.0,
            x2: 1.0,
            y2: 1.0,
        }),
        UiTimingFunctionData::Steps(UiSteps {
            count: 3,
            position: UiStepPosition::JumpBoth,
        }),
    ] {
        let timing = UiTimingFunction::new(data);
        assert_eq!(UiTimingFunction::abi_read(&encoded(&timing)), Ok(timing));
    }
}

#[test]
fn a_stepped_curve_needs_at_least_one_step() {
    let steps = UiSteps {
        count: 0,
        position: UiStepPosition::JumpStart,
    };
    assert!(matches!(
        UiSteps::abi_read(&encoded(&steps)),
        Err(AbiError::OutOfRange { field: "count", .. })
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
    assert_eq!(
        names,
        vec!["offset_x", "offset_y", "blur", "spread", "color", "inset"]
    );
    assert_eq!(UiShadow::abi_read(&encoded(&shadow)), Ok(shadow));
}
