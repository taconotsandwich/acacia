use crate::{EditorWindow, WindowStateValue, editor_serializable, editor_window};
use std::collections::{BTreeMap, HashSet};

#[editor_serializable]
#[derive(Default, Debug, PartialEq)]
struct Nested {
    label: String,
    values: Vec<Option<i32>>,
}

#[editor_serializable]
#[derive(Default, Debug, PartialEq)]
enum Mode {
    #[default]
    Empty,
    Named {
        label: String,
    },
    Tuple(u32, bool),
}

#[derive(Default)]
struct Window {
    count: i32,
    nested: Nested,
    mode: Mode,
    map: BTreeMap<String, Vec<u8>>,
}
#[editor_window(fields = [count, nested, mode, map])]
impl EditorWindow for Window {}

#[test]
fn generated_binary_window_fields_round_trip_owned_values_and_enums() {
    let window = Window {
        count: 42,
        nested: Nested {
            label: "saved".into(),
            values: vec![Some(7), None],
        },
        mode: Mode::Named {
            label: "value".into(),
        },
        map: BTreeMap::from([("bytes".into(), vec![0, 255])]),
    };
    let bytes = window.capture_fields().unwrap();
    assert!(bytes.starts_with(b"ARWF"));
    let mut restored = Window::default();
    restored.restore_fields(&bytes).unwrap();
    assert_eq!(restored.count, window.count);
    assert_eq!(restored.nested, window.nested);
    assert_eq!(restored.mode, window.mode);
    assert_eq!(restored.map, window.map);
    for mode in [Mode::Empty, Mode::Tuple(3, true)] {
        assert_eq!(
            Mode::decode_state(&mode.encode_state().unwrap()).unwrap(),
            mode
        );
    }
}

#[test]
fn missing_removed_and_changed_field_types_leave_defaults_and_corruption_is_transactional() {
    let mut writer = crate::window_state::WindowFieldsWriter::default();
    writer.field("removed", &42u32).unwrap();
    writer.field("count", &"old shape".to_owned()).unwrap();
    let bytes = writer.finish().unwrap();
    let mut window = Window {
        count: 7,
        ..Default::default()
    };
    window.restore_fields(&bytes).unwrap();
    assert_eq!(window.count, 7);
    let valid = window.capture_fields().unwrap();
    for length in 0..valid.len() {
        assert!(window.restore_fields(&valid[..length]).is_err());
        assert_eq!(window.count, 7);
    }
    let mut old = valid;
    old[4] = 0;
    assert!(window.restore_fields(&old).unwrap_err().contains("version"));
}

#[test]
fn state_maps_sets_arrays_and_boxed_values_have_bounded_deterministic_codecs() {
    let values = HashSet::from(["one".to_owned(), "two".to_owned()]);
    let encoded = values.encode_state().unwrap();
    assert_eq!(HashSet::<String>::decode_state(&encoded).unwrap(), values);
    let value = Box::new([Some(1u64), None]);
    assert_eq!(
        Box::<[Option<u64>; 2]>::decode_state(&value.encode_state().unwrap()).unwrap(),
        value
    );
    assert!(Vec::<u8>::decode_state(&u32::MAX.to_le_bytes()).is_err());
    assert!(bool::decode_state(&[2]).is_err());
}

#[test]
fn math_duration_and_asset_values_round_trip_without_engine_objects() {
    let vector = glam::Vec3::new(1.0, 2.0, f32::INFINITY);
    assert_eq!(
        glam::Vec3::decode_state(&vector.encode_state().unwrap()).unwrap(),
        vector
    );
    let matrix = glam::Mat4::IDENTITY;
    assert_eq!(
        glam::Mat4::decode_state(&matrix.encode_state().unwrap()).unwrap(),
        matrix
    );
    let duration = std::time::Duration::from_millis(1234);
    assert_eq!(
        std::time::Duration::decode_state(&duration.encode_state().unwrap()).unwrap(),
        duration
    );
    let asset = acacia_core::AssetId::from_stable_name("state-fixture");
    assert_eq!(
        acacia_core::AssetId::decode_state(&asset.encode_state().unwrap()).unwrap(),
        asset
    );
}
