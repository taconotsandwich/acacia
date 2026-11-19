use super::{TreeWriter, is_null, key_of, key_segment, null, sort_set};
use acacia_binary::Value;
use alloc::string::String;
use alloc::vec;

#[test]
fn depth_stops_past_sixty_four_objects() {
    let mut writer = TreeWriter::new();
    for _ in 0..64 {
        writer.enter().expect("within the limit");
    }
    let error = writer.enter().expect_err("one past the limit");
    assert_eq!(
        error.detail(),
        "objects nest deeper than 64 levels; a by-value class may refer back to itself."
    );
}

#[test]
fn ids_count_from_one_in_write_order() {
    let mut writer = TreeWriter::new();
    assert_eq!(writer.add_id(40), 1);
    assert_eq!(writer.add_id(8), 2);
    assert_eq!(writer.id_of(40), Some(1));
    assert_eq!(writer.id_of(9), None);
}

#[test]
fn keys_escape_a_leading_dollar_and_quotes() {
    assert_eq!(key_of("$gold"), "$$gold");
    assert_eq!(key_of("wood"), "wood");
    assert_eq!(key_segment("say \"hi\""), "[\"say \\\"hi\\\"\"]");
}

#[test]
fn sets_sort_null_then_integers_then_utf8_strings() {
    let mut items = vec![
        Value::String(String::from("zeta")),
        Value::Integer(7),
        null(),
        Value::String(String::from("Alpha")),
        Value::Integer(-2),
    ];
    sort_set(&mut items);
    assert!(is_null(&items[0]));
    assert_eq!(items[1], Value::Integer(-2));
    assert_eq!(items[2], Value::Integer(7));
    assert_eq!(items[3], Value::String(String::from("Alpha")));
    assert_eq!(items[4], Value::String(String::from("zeta")));
}
