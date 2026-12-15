//! Codec, layout, and validation behaviour of the ABI spine.

use crate::abi::{
    ABI_OPTION_RECORD_LIMIT, ABI_OPTION_VALUE_LIMIT, AbiDecodeError, AbiEnum, AbiRecord, AbiType, AbiUnion, UIBool,
    UIBool8, UIExtent, UIReserved32, UIUnitScalar, abi_align_up, abi_is_zeroed, abi_max, abi_max_align,
};
use crate::arena::{UISliceRef, UIStringRef};
use crate::ids::{UICommandId, UIElementId};
use crate::option::{UIOptionElementId, UIOptionI64, UIOptionValue};
use crate::value::{UICollectionKey, UIValue, UIValueData, UIValueKind};

fn encoded<T: AbiType>(value: &T) -> Vec<u8> {
    let mut bytes = vec![0u8; T::ABI_SIZE as usize];
    value.abi_write(&mut bytes);
    bytes
}

fn round_trip<T: AbiType + PartialEq + core::fmt::Debug>(value: T) {
    let bytes = encoded(&value);
    assert_eq!(bytes.len(), T::ABI_SIZE as usize);
    assert_eq!(T::abi_read(&bytes), Ok(value));
}

#[test]
fn align_up_rounds_to_the_next_multiple() {
    assert_eq!(abi_align_up(0, 8), 0);
    assert_eq!(abi_align_up(1, 8), 8);
    assert_eq!(abi_align_up(8, 8), 8);
    assert_eq!(abi_align_up(100, 8), 104);
    assert_eq!(abi_max(&[1, 7, 3]), 7);
    assert_eq!(abi_max(&[]), 0);
    assert_eq!(abi_max_align(&[]), 1);
}

#[test]
fn scalars_round_trip_little_endian() {
    round_trip(0x0102_0304_u32);
    round_trip(-1_i64);
    round_trip(1.5_f32);
    round_trip(1.5_f64);
    round_trip([1.0_f32, 2.0, 3.0, 4.0]);
    round_trip([7u8; 16]);
    assert_eq!(encoded(&0x0102_0304_u32), vec![0x04, 0x03, 0x02, 0x01]);
}

#[test]
fn a_truncated_buffer_is_rejected_before_decoding() {
    assert_eq!(
        u32::abi_read(&[0, 0, 0]),
        Err(AbiDecodeError::Truncated {
            record: "u32",
            needed: 4,
            available: 3,
        })
    );
}

#[test]
fn non_finite_floats_are_rejected() {
    let bytes = f32::NAN.to_le_bytes();
    assert!(matches!(f32::abi_read(&bytes), Err(AbiDecodeError::NonFinite { .. })));
    let bytes = f64::INFINITY.to_le_bytes();
    assert!(matches!(f64::abi_read(&bytes), Err(AbiDecodeError::NonFinite { .. })));
}

#[test]
fn constrained_scalars_reject_values_outside_their_range() {
    assert!(matches!(
        UIBool::abi_read(&2u32.to_le_bytes()),
        Err(AbiDecodeError::NotBoolean { .. })
    ));
    assert!(matches!(
        UIBool8::abi_read(&[2]),
        Err(AbiDecodeError::NotBoolean { .. })
    ));
    assert!(matches!(
        UIReserved32::abi_read(&1u32.to_le_bytes()),
        Err(AbiDecodeError::ReservedNotZero { .. })
    ));
    assert!(matches!(
        UIExtent::abi_read(&(-1.0f32).to_le_bytes()),
        Err(AbiDecodeError::OutOfRange { .. })
    ));
    assert!(matches!(
        UIUnitScalar::abi_read(&1.5f32.to_le_bytes()),
        Err(AbiDecodeError::OutOfRange { .. })
    ));
    assert_eq!(UIUnitScalar::abi_read(&1.0f32.to_le_bytes()), Ok(UIUnitScalar::ONE));
}

#[test]
fn an_extent_reads_back_the_size_it_was_given() {
    assert_eq!(UIExtent::new(2.5).map(UIExtent::get), Some(2.5));
    assert_eq!(UIExtent::abi_read(&7.0f32.to_le_bytes()).map(UIExtent::get), Ok(7.0));
    assert_eq!(UIExtent::ZERO.get(), 0.0);
}

#[test]
fn a_record_reports_the_offsets_the_compiler_chose() {
    let fields = UIElementId::ABI_FIELDS;
    let names: Vec<&str> = fields.iter().map(|field| field.name).collect();
    assert_eq!(names, vec!["slot", "generation", "reserved"]);
    assert_eq!(fields[0].offset, 0);
    assert_eq!(fields[0].size, 8);
    assert_eq!(fields[1].offset, 8);
    assert_eq!(fields[2].offset, 12);
    assert_eq!(<UIElementId as AbiType>::ABI_SIZE, 16);
    assert_eq!(<UIElementId as AbiType>::ABI_ALIGN, 8);
}

#[test]
fn a_record_round_trips_through_its_declared_bytes() {
    round_trip(UIElementId::new(7, 3));
    round_trip(UIStringRef {
        offset: 64,
        byte_len: 5,
    });
}

#[test]
fn record_padding_is_written_as_zero() {
    let value = UICollectionKey::integer(-5);
    let bytes = encoded(&value);
    assert_eq!(bytes.len(), 24);
    assert_eq!(&bytes[4..8], &[0, 0, 0, 0]);
}

#[test]
fn a_record_rejects_an_unknown_discriminant_in_a_field() {
    let mut bytes = encoded(&UICollectionKey::integer(1));
    bytes[0] = 9;
    assert_eq!(
        UICollectionKey::abi_read(&bytes),
        Err(AbiDecodeError::UnknownDiscriminant {
            enumeration: "UICollectionKeyKind",
            value: 9,
        })
    );
}

#[test]
fn a_collection_key_rejects_a_populated_inactive_field() {
    let mut key = UICollectionKey::integer(1);
    key.text = UIStringRef {
        offset: 32,
        byte_len: 4,
    };
    let bytes = encoded(&key);
    assert!(matches!(
        UICollectionKey::abi_read(&bytes),
        Err(AbiDecodeError::ReservedNotZero { field: "text", .. })
    ));
}

#[test]
fn an_enum_lists_every_variant_with_its_discriminant() {
    let variants = UIValueKind::ABI_VARIANTS;
    assert_eq!(variants.len(), UIValueKind::ALL.len());
    for (index, variant) in variants.iter().enumerate() {
        assert_eq!(variant.discriminant, index as u32);
        assert_eq!(variant.payload, None);
    }
    assert_eq!(<UIValueKind as AbiEnum>::ABI_REPR, "u32");
    assert_eq!(UIValueKind::from_u32(99), None);
}

#[test]
fn a_union_round_trips_every_variant() {
    for data in [
        UIValueData::None,
        UIValueData::Boolean(UIBool8::TRUE),
        UIValueData::Integer(-9),
        UIValueData::Number(0.25),
        UIValueData::Text(UIStringRef {
            offset: 40,
            byte_len: 2,
        }),
        UIValueData::Color([0.0, 0.5, 1.0, 1.0]),
        UIValueData::AssetId([3u8; 16]),
        UIValueData::CollectionKey(UICollectionKey::integer(4)),
        UIValueData::CollectionKeys(UISliceRef::new(48, 2)),
    ] {
        let value = UIValue::new(data);
        assert_eq!(value.kind(), data.kind());
        assert_eq!(value.data(), Ok(data));
        round_trip(value);
    }
}

#[test]
fn a_union_zeroes_the_payload_bytes_its_variant_does_not_use() {
    let value = UIValue::integer(1);
    let bytes = value.payload_bytes();
    assert_eq!(value.active_payload_len(), 8);
    assert!(bytes[8..].iter().all(|byte| *byte == 0));
}

#[test]
fn a_union_rejects_a_dirty_payload_tail() {
    let mut bytes = encoded(&UIValue::integer(1));
    let tail = <UIValue as AbiUnion>::ABI_PAYLOAD_OFFSET as usize + 8;
    bytes[tail] = 1;
    assert!(matches!(
        UIValue::abi_read(&bytes),
        Err(AbiDecodeError::ReservedNotZero { field: "payload", .. })
    ));
}

#[test]
fn a_union_rejects_an_unknown_discriminant() {
    let mut bytes = encoded(&UIValue::none());
    bytes[0] = 40;
    assert!(matches!(
        UIValue::abi_read(&bytes),
        Err(AbiDecodeError::UnknownDiscriminant { .. })
    ));
}

#[test]
fn a_union_describes_its_discriminant_and_payloads() {
    assert_eq!(<UIValue as AbiUnion>::ABI_DISCRIMINANT, "UIValueKind");
    assert_eq!(<UIValue as AbiUnion>::ABI_PAYLOAD_OFFSET, 8);
    assert_eq!(<UIValue as AbiUnion>::ABI_PAYLOAD_SIZE, 24);
    let variants = <UIValue as AbiUnion>::ABI_VARIANTS;
    assert_eq!(variants[0].payload, None);
    assert_eq!(variants[2].payload, Some("i64"));
    assert_eq!(variants[8].payload, Some("UISliceRef"));
}

#[test]
fn an_absent_option_is_all_zero_bytes() {
    let absent = UIOptionI64::none();
    assert_eq!(absent.get(), None);
    assert!(abi_is_zeroed(&absent.value));
    assert!(encoded(&absent).iter().all(|byte| *byte == 0));
    round_trip(absent);
}

#[test]
fn every_option_specialization_has_a_zeroed_absent_form() {
    assert!(!UIOptionI64::none().is_present());
    assert!(!UIOptionElementId::none().is_present());
    assert!(!UIOptionValue::none().is_present());
    assert_eq!(UIOptionValue::none().value.kind(), UIValueKind::None);
}

crate::abi_record! {
    /// A value exactly as wide as an option may wrap.
    pub struct WidestOptionValue {
        pub first: [u8; 16],
        pub second: [u8; 16],
        pub third: [u8; 16],
        pub fourth: [u8; 16],
    }
}

crate::abi_option! {
    /// An option around the widest value an option may wrap.
    pub struct WidestOption(WidestOptionValue);
}

#[test]
fn an_option_around_the_widest_value_it_may_wrap_has_a_zeroed_absent_form() {
    assert_eq!(
        <WidestOptionValue as AbiType>::ABI_SIZE as usize,
        ABI_OPTION_VALUE_LIMIT
    );
    assert_eq!(<WidestOption as AbiType>::ABI_SIZE as usize, ABI_OPTION_RECORD_LIMIT);

    let absent = WidestOption::none();
    assert!(!absent.is_present());
    assert_eq!(absent.get(), None);
    assert!(encoded(&absent).iter().all(|byte| *byte == 0));

    let value = WidestOptionValue {
        first: [1; 16],
        second: [2; 16],
        third: [3; 16],
        fourth: [4; 16],
    };
    let present = WidestOption::some(value);
    assert_eq!(present.get(), Some(value));
    round_trip(present);
}

#[test]
fn a_present_option_round_trips_its_value() {
    round_trip(UIOptionI64::some(-12));
    assert_eq!(UIOptionI64::some(-12).get(), Some(-12));
    assert_eq!(UIOptionI64::from(Some(3)).get(), Some(3));
    assert_eq!(UIOptionI64::from(None).get(), None);
}

#[test]
fn an_absent_option_carrying_a_value_is_rejected() {
    let mut absent = UIOptionI64::none();
    absent.value = 7;
    let bytes = encoded(&absent);
    assert!(matches!(
        UIOptionI64::abi_read(&bytes),
        Err(AbiDecodeError::ReservedNotZero { field: "value", .. })
    ));
}

#[test]
fn a_slice_reference_carries_its_element_type() {
    assert_eq!(
        <UISliceRef<UICollectionKey> as AbiType>::ABI_ELEMENT,
        Some("UICollectionKey")
    );
    assert_eq!(<UISliceRef<UICollectionKey> as AbiType>::ABI_SIZE, 8);
    round_trip(UISliceRef::<UICollectionKey>::new(64, 3));
}

#[test]
fn an_empty_reference_must_sit_at_offset_zero() {
    let mut bytes = vec![0u8; 8];
    64u32.abi_write(&mut bytes[0..4]);
    assert!(matches!(
        UISliceRef::<UICollectionKey>::abi_read(&bytes),
        Err(AbiDecodeError::OutOfRange { .. })
    ));
    assert!(matches!(
        UIStringRef::abi_read(&bytes),
        Err(AbiDecodeError::OutOfRange { .. })
    ));
}

#[test]
fn an_identifier_keeps_its_declared_width() {
    assert_eq!(<UICommandId as AbiType>::ABI_SIZE, 8);
    assert_eq!(<crate::ids::UIPropertyId as AbiType>::ABI_SIZE, 4);
    round_trip(UICommandId::new(u64::MAX));
    assert!(UICommandId::ZERO.is_zero());
}
