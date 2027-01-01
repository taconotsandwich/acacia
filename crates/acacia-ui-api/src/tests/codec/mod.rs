//! Round-trip and malformed-input validation tests for `value_codec` and `event_codec`.

use crate::event_codec::{FFI_UI_EVENT_HEADER_SIZE, decode_ui_event, encode_ui_event};
use crate::style::{UIFillRule, UITextRange};
use crate::value::{
    UIBindingWrite, UICollectionChange, UICollectionField, UICollectionKey, UICollectionRecord, UIDrawKind, UIValue,
};
use crate::value_codec::{
    UICodecError, UIDrawItemPayload, decode_binding_writes, decode_collection_changes, decode_collection_key,
    decode_collection_keys, decode_collection_records, decode_draw_items, decode_text_ranges, decode_value,
    encode_binding_writes, encode_collection_changes, encode_collection_key, encode_collection_keys,
    encode_collection_records, encode_draw_items, encode_text_ranges, encode_value,
};
use crate::web_event::UIEvent;
use acacia_core::{Color, Vector2, Vector3, Vector4};

#[test]
fn all_ui_value_variants_round_trip_and_reject_invalid_inputs() {
    let values = [
        UIValue::None,
        UIValue::Boolean(true),
        UIValue::Boolean(false),
        UIValue::Integer(-42),
        UIValue::Number(3.5),
        UIValue::Text("hello".into()),
        UIValue::Color(Color::new(0.1, 0.2, 0.3, 1.0)),
        UIValue::AssetId(acacia_core::engine::asset_id_from_bytes([7u8; 16])),
        UIValue::CollectionKey(UICollectionKey::Integer(99)),
        UIValue::CollectionKey(UICollectionKey::Text("item-a".into())),
        UIValue::CollectionKeys(vec![UICollectionKey::Integer(1), UICollectionKey::Text("two".into())]),
        UIValue::Vec2(Vector2::new(1.0, 2.0)),
        UIValue::Vec3(Vector3::new(1.0, 2.0, 3.0)),
        UIValue::Vec4(Vector4::new(1.0, 2.0, 3.0, 4.0)),
    ];
    for value in values {
        let bytes = encode_value(&value).unwrap();
        assert_eq!(decode_value(&bytes).unwrap(), value);
        let mut with_trailing = bytes.clone();
        with_trailing.push(0);
        assert_eq!(decode_value(&with_trailing), Err(UICodecError::TrailingBytes));
    }

    assert_eq!(
        encode_value(&UIValue::Number(f64::NAN)),
        Err(UICodecError::NonFiniteFloat)
    );
    assert_eq!(
        encode_value(&UIValue::Vec2(Vector2::new(f32::INFINITY, 0.0))),
        Err(UICodecError::NonFiniteFloat)
    );
    let mut too_bright = vec![5];
    for channel in [1.0_f32, 2.0, 0.0, 1.0] {
        too_bright.extend_from_slice(&channel.to_le_bytes());
    }
    assert_eq!(decode_value(&too_bright), Err(UICodecError::ColorOutOfRange));
    assert!(matches!(
        decode_value(&[99]),
        Err(UICodecError::InvalidDiscriminant {
            what: "UIValue",
            value: 99
        })
    ));
    assert_eq!(decode_value(&[]), Err(UICodecError::Truncated));
}

#[test]
fn keys_bindings_collections_ranges_and_draw_items_round_trip() {
    let key = UICollectionKey::Text("alpha".into());
    assert_eq!(
        decode_collection_key(&encode_collection_key(&key).unwrap()).unwrap(),
        key
    );

    let keys = vec![UICollectionKey::Integer(5), UICollectionKey::Text("beta".into())];
    assert_eq!(
        decode_collection_keys(&encode_collection_keys(&keys).unwrap()).unwrap(),
        keys
    );

    let writes = vec![
        UIBindingWrite::new("score", 123_i64),
        UIBindingWrite::new("label", "ok"),
    ];
    assert_eq!(
        decode_binding_writes(&encode_binding_writes(&writes).unwrap()).unwrap(),
        writes
    );

    let records = vec![
        UICollectionRecord::new(1_i64, vec![UICollectionField::new("name", "Root")]),
        UICollectionRecord {
            key: UICollectionKey::Text("child".into()),
            parent: Some(UICollectionKey::Integer(1)),
            fields: vec![UICollectionField::new("enabled", true)],
        },
    ];
    assert_eq!(
        decode_collection_records(&encode_collection_records(&records).unwrap()).unwrap(),
        records
    );

    let changes = vec![
        UICollectionChange::Insert {
            record: records[0].clone(),
            after: None,
        },
        UICollectionChange::Update {
            key: UICollectionKey::Integer(1),
            fields: vec![UICollectionField::new("name", "Updated")],
        },
        UICollectionChange::Move {
            key: UICollectionKey::Text("child".into()),
            after: Some(UICollectionKey::Integer(1)),
        },
        UICollectionChange::Remove(UICollectionKey::Integer(1)),
        UICollectionChange::Clear,
    ];
    assert_eq!(
        decode_collection_changes(&encode_collection_changes(&changes).unwrap()).unwrap(),
        changes
    );

    let ranges = vec![UITextRange {
        start: 0,
        end: 5,
        class: "keyword".into(),
    }];
    assert_eq!(
        decode_text_ranges(&encode_text_ranges(&ranges).unwrap()).unwrap(),
        ranges
    );

    let draw = vec![UIDrawItemPayload {
        kind: UIDrawKind::Path,
        fill_rule: UIFillRule::EvenOdd,
        bounds: [1.0, 2.0, 10.0, 20.0],
        fill: [1.0, 0.0, 0.0, 1.0],
        stroke: [0.0, 1.0, 0.0, 1.0],
        stroke_width: 2.0,
        font_size: 0.0,
        data: "M0 0 L10 10".into(),
    }];
    assert_eq!(decode_draw_items(&encode_draw_items(&draw).unwrap()).unwrap(), draw);
}

#[test]
fn event_codec_rejects_truncated_and_corrupted_headers() {
    let event = UIEvent::new("custom-ev", true, true);
    let mut bytes = encode_ui_event(&event).unwrap();
    assert!(bytes.len() >= FFI_UI_EVENT_HEADER_SIZE);
    assert_eq!(decode_ui_event(&bytes, None, None, None).unwrap(), event);

    assert_eq!(
        decode_ui_event(&bytes[..16], None, None, None),
        Err(UICodecError::Truncated)
    );

    let mut bad_reserved = bytes.clone();
    bad_reserved[164] = 1;
    assert_eq!(
        decode_ui_event(&bad_reserved, None, None, None),
        Err(UICodecError::ReservedNotZero)
    );

    bytes[162] = 99;
    assert!(matches!(
        decode_ui_event(&bytes, None, None, None),
        Err(UICodecError::InvalidDiscriminant {
            what: "detail_kind",
            value: 99
        })
    ));
}
