//! The nested view of a struct field: both authored spellings, the conflict
//! between them, per-member former keys, and lists of struct elements.

use super::fields;
use crate::authored_fields::AuthoredFieldError;
use acacia_binary::Value;

#[test]
fn a_nested_table_and_literal_dotted_keys_merge_into_one_view() {
    let f = fields(
        r#"
        "stats.name" = "scout"
        "stats.inner.x" = 1.5
        [stats]
        hp = 3
        "#,
    );
    let stats = f.nested("stats", &[], "Stats").unwrap().unwrap();
    assert_eq!(stats.read_i32("hp").unwrap(), Some(3));
    assert_eq!(stats.read_string("name").unwrap().as_deref(), Some("scout"));
    let inner = stats.nested("inner", &[], "Inner").unwrap().unwrap();
    assert_eq!(inner.read_f32("x").unwrap(), Some(1.5));
    assert!(f.contains("stats"));
}

#[test]
fn a_struct_field_with_no_authored_member_is_absent() {
    let f = fields("other = 1");
    assert!(f.nested("stats", &[], "Stats").unwrap().is_none());
    assert!(!f.contains("stats"));
}

#[test]
fn one_member_spelled_both_ways_is_an_error() {
    let f = fields(
        r#"
        "stats.hp" = 2
        [stats]
        hp = 1
        "#,
    );
    let error = f.nested("stats", &[], "Stats").unwrap_err();
    let AuthoredFieldError::TypeMismatch { field, detail, .. } = error else {
        panic!("expected a mismatch, found {error:?}");
    };
    assert_eq!(field, "stats.hp");
    assert_eq!(detail, "appears in both literal and dotted-table form");
}

#[test]
fn a_struct_field_that_is_not_a_table_is_a_mismatch() {
    let f = fields("stats = 4");
    let error = f.nested("stats", &[], "Stats").unwrap_err();
    assert!(
        matches!(&error, AuthoredFieldError::TypeMismatch { field, expected: "Stats", .. } if field == "stats"),
        "{error:?}"
    );
}

#[test]
fn former_keys_fill_only_the_members_the_current_key_lacks() {
    let f = fields(
        r#"
        [stats]
        hp = 3
        [old_stats]
        hp = 9
        name = "kept"
        "#,
    );
    let stats = f.nested("stats", &["old_stats"], "Stats").unwrap().unwrap();
    assert_eq!(
        stats.read_i32("hp").unwrap(),
        Some(3),
        "the current key wins"
    );
    assert_eq!(stats.read_string("name").unwrap().as_deref(), Some("kept"));
}

#[test]
fn list_elements_are_views_and_a_bad_element_names_its_index() {
    let f = fields(
        r#"
        squad = [{ hp = 1 }, { hp = 2, "inner.x" = 0.5 }]
        "#,
    );
    let squad = f.nested_list("squad", &[], "Stats").unwrap().unwrap();
    assert_eq!(squad.len(), 2);
    assert_eq!(squad[1].read_i32("hp").unwrap(), Some(2));
    let inner = squad[1].nested("inner", &[], "Inner").unwrap().unwrap();
    assert_eq!(inner.read_f32("x").unwrap(), Some(0.5));

    let f = fields("squad = [{ hp = 1 }, 7]");
    let error = f.nested_list("squad", &[], "Stats").unwrap_err();
    assert!(
        matches!(&error, AuthoredFieldError::TypeMismatch { field, .. } if field == "squad[1]"),
        "{error:?}"
    );
}

#[test]
fn a_list_reads_whole_from_the_first_authored_former_key() {
    let f = fields("old = [{ hp = 5 }]");
    let squad = f.nested_list("squad", &["old"], "Stats").unwrap().unwrap();
    assert_eq!(squad[0].value("hp"), Some(&Value::Integer(5)));
}

#[test]
fn an_error_from_inside_a_member_reports_its_full_path() {
    let error = AuthoredFieldError::TypeMismatch {
        field: "hp".into(),
        expected: "i32",
        detail: "x".into(),
    }
    .within("squad[2]");
    assert!(
        matches!(&error, AuthoredFieldError::TypeMismatch { field, .. } if field == "squad[2].hp"),
        "{error:?}"
    );
}
