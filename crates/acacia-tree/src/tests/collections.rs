use crate::codec::TreeCodec;
use crate::enums::tests::Damage;
use crate::leaves::tests::{read, written};
use crate::reader::{LoadMode, TreeReader};
use crate::writer::null;
use acacia_binary::{Table, Value};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

fn text(value: &str) -> Value {
    Value::String(String::from(value))
}

fn table(entries: &[(&str, Value)]) -> Value {
    Value::Table(
        entries
            .iter()
            .map(|(key, value)| (String::from(*key), value.clone()))
            .collect(),
    )
}

fn failure<T: TreeCodec + core::fmt::Debug>(tree: &Value) -> (String, String) {
    let error = read::<T>(tree).expect_err("fails");
    (error.path().to_string(), error.detail().to_string())
}

#[test]
fn arrays_keep_their_order_and_name_the_failing_index() {
    let tree = Value::Array(vec![Value::Integer(3), Value::Integer(1)]);
    assert_eq!(written(vec![3_i32, 1]), Ok(tree.clone()));
    assert_eq!(read::<Vec<i32>>(&tree), Ok(vec![3, 1]));
    let bad = Value::Array(vec![Value::Integer(1), text("two")]);
    assert_eq!(
        failure::<Vec<i32>>(&bad),
        (
            String::from("[1]"),
            String::from("Expected an integer, found the string 'two'.")
        )
    );
    let root = Table::new();
    let mut lenient = TreeReader::new(LoadMode::Lenient, &root, false);
    let error = Vec::<i32>::read_new(&mut lenient, &bad).expect_err("whole array fails");
    assert_eq!(error.path(), "");
}

#[test]
fn nullable_elements_write_null() {
    let tree = Value::Array(vec![text("b"), null(), text("a")]);
    let names = vec![Some(String::from("b")), None, Some(String::from("a"))];
    assert_eq!(written(names.clone()), Ok(tree.clone()));
    assert_eq!(read::<Vec<Option<String>>>(&tree), Ok(names));
}

#[test]
fn sets_sort_and_reject_repeats() {
    let numbers = BTreeSet::from([10_i32, -2, 7]);
    let sorted = Value::Array(vec![
        Value::Integer(-2),
        Value::Integer(7),
        Value::Integer(10),
    ]);
    assert_eq!(written(numbers.clone()), Ok(sorted.clone()));
    assert_eq!(read::<BTreeSet<i32>>(&sorted), Ok(numbers));
    let names = BTreeSet::from([
        None,
        Some(String::from("zeta")),
        Some(String::from("Alpha")),
    ]);
    assert_eq!(
        written(names),
        Ok(Value::Array(vec![null(), text("Alpha"), text("zeta")]))
    );
    let repeat = Value::Array(vec![Value::Integer(1), Value::Integer(1)]);
    assert_eq!(
        failure::<BTreeSet<i32>>(&repeat),
        (
            String::from("[1]"),
            String::from("the element appears twice.")
        )
    );
}

#[test]
fn dictionaries_write_in_utf8_key_order() {
    let slots = BTreeMap::from([
        (2_i32, String::from("main")),
        (10, String::from("back")),
        (-1, String::from("off")),
    ]);
    let tree = table(&[
        ("-1", text("off")),
        ("10", text("back")),
        ("2", text("main")),
    ]);
    assert_eq!(written(slots.clone()), Ok(tree.clone()));
    assert_eq!(read::<BTreeMap<i32, String>>(&tree), Ok(slots));
    let costs = BTreeMap::from([(String::from("$gold"), 5_i32)]);
    assert_eq!(written(costs), Ok(table(&[("$$gold", Value::Integer(5))])));
}

#[test]
fn dictionary_keys_fail_with_their_stored_text() {
    assert_eq!(
        failure::<BTreeMap<String, i32>>(&table(&[("$gold", Value::Integer(5))])),
        (
            String::from("[\"$gold\"]"),
            String::from("Dictionary key '$gold' starts with a single '$', which is reserved.")
        )
    );
    assert_eq!(
        failure::<BTreeMap<i32, String>>(&table(&[("+2", text("a"))])),
        (
            String::from("[\"+2\"]"),
            String::from("Dictionary key '+2' is not an integer in canonical decimal form.")
        )
    );
    let decoded_twice = table(&[("Fire", Value::Float(0.5)), ("fire", Value::Float(0.25))]);
    assert_eq!(
        failure::<BTreeMap<Damage, f32>>(&decoded_twice),
        (
            String::from("[\"fire\"]"),
            String::from("the key appears twice.")
        )
    );
}

#[cfg(feature = "std")]
#[test]
fn hash_collections_write_the_same_trees() {
    use std::collections::{HashMap, HashSet};
    let numbers: HashSet<i32> = HashSet::from([10, -2, 7]);
    let sorted = Value::Array(vec![
        Value::Integer(-2),
        Value::Integer(7),
        Value::Integer(10),
    ]);
    assert_eq!(written(numbers.clone()), Ok(sorted.clone()));
    assert_eq!(read::<HashSet<i32>>(&sorted), Ok(numbers));
    let slots: HashMap<i32, String> =
        HashMap::from([(2, String::from("main")), (-1, String::from("off"))]);
    let tree = table(&[("-1", text("off")), ("2", text("main"))]);
    assert_eq!(written(slots.clone()), Ok(tree.clone()));
    assert_eq!(read::<HashMap<i32, String>>(&tree), Ok(slots));
}
