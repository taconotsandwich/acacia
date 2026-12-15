use crate::{EditorWindow, editor_window, serializable};
use acacia_binary::binary_value::{decode_table, encode_table};
use acacia_binary::{Table, Value};
use std::collections::BTreeMap;

#[serializable(name = "Tests.Nested")]
#[derive(Default, Debug, Clone, PartialEq)]
struct Nested {
    label: String,
    values: Vec<Option<i32>>,
}

#[serializable(name = "Tests.Mode")]
#[derive(Default, Debug, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Empty,
    Named,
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

/// The same fields as a serializable type: a window stores the tree it would write.
#[serializable(name = "Tests.Window")]
#[derive(Default)]
struct Mirror {
    count: i32,
    nested: Nested,
    mode: Mode,
    map: BTreeMap<String, Vec<u8>>,
}

#[derive(Default)]
struct Quiet;
impl EditorWindow for Quiet {}

fn saved() -> Window {
    Window {
        count: 42,
        nested: Nested {
            label: "saved".into(),
            values: vec![Some(7), None],
        },
        mode: Mode::Named,
        map: BTreeMap::from([("bytes".into(), vec![0, 255])]),
    }
}

fn tree_of(entries: &[(&str, Value)]) -> Vec<u8> {
    let table: Table = entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect();
    encode_table(&table).unwrap()
}

#[test]
fn window_fields_round_trip_as_the_tree_a_serializable_type_writes() {
    let mut window = saved();
    let bytes = window.capture_fields().unwrap();
    let mut mirror = Mirror {
        count: window.count,
        nested: window.nested.clone(),
        mode: window.mode,
        map: window.map.clone(),
    };
    assert_eq!(bytes, acacia_tree::write(&mut mirror).unwrap());
    let table = decode_table(&bytes).unwrap();
    assert_eq!(
        table.keys().map(String::as_str).collect::<Vec<_>>(),
        ["count", "map", "mode", "nested"]
    );
    assert_eq!(table["mode"], Value::String("Named".into()));

    let mut restored = Window::default();
    restored.restore_fields(&bytes).unwrap();
    assert_eq!(restored.count, window.count);
    assert_eq!(restored.nested, window.nested);
    assert_eq!(restored.mode, window.mode);
    assert_eq!(restored.map, window.map);
}

#[test]
fn a_missing_field_keeps_its_value() {
    let mut window = saved();
    window
        .restore_fields(&tree_of(&[("count", Value::Integer(9))]))
        .unwrap();
    assert_eq!(window.count, 9);
    assert_eq!(window.nested, saved().nested);
}

#[test]
fn a_failed_restore_names_the_path_and_leaves_the_window_as_it_was() {
    let cases = [
        (
            tree_of(&[("count", Value::Integer(9)), ("removed", Value::Integer(1))]),
            "removed",
            Some("unknown key."),
        ),
        (
            tree_of(&[
                ("count", Value::Integer(9)),
                ("nested", Value::String("old shape".into())),
            ]),
            "nested",
            None,
        ),
        (
            tree_of(&[("count", Value::Integer(9)), ("mode", Value::String("Gone".into()))]),
            "mode",
            None,
        ),
    ];
    for (bytes, expected_path, expected_detail) in cases {
        let mut window = saved();
        let error = window.restore_fields(&bytes).unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<crate::WindowStateError>(),
                Some(crate::WindowStateError::Tree(tree))
                    if tree.path() == expected_path
                        && expected_detail.is_none_or(|detail| tree.detail() == detail)
            ),
            "{error}"
        );
        assert_eq!(window.count, 42, "{error}");
        assert_eq!(window.mode, Mode::Named, "{error}");
    }

    let mut window = saved();
    let valid = window.capture_fields().unwrap();
    for length in 0..valid.len() {
        assert!(window.restore_fields(&valid[..length]).is_err());
        assert_eq!(window.count, 42);
    }
}

#[test]
fn a_window_without_fields_stores_an_empty_tree() {
    let mut quiet = Quiet;
    let bytes = quiet.capture_fields().unwrap();
    assert_eq!(decode_table(&bytes).unwrap(), Table::new());
    quiet.restore_fields(&bytes).unwrap();
    let error = quiet
        .restore_fields(&tree_of(&[("count", Value::Integer(1))]))
        .unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<crate::WindowStateError>(),
            Some(crate::WindowStateError::Tree(tree))
                if tree.path() == "count" && tree.detail() == "unknown key."
        ),
        "{error}"
    );
}
