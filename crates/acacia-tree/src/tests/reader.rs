use super::{LoadMode, TreeReader, integer_key, string_key, uint64_key};
use acacia_binary::{Table, Value};
use alloc::string::String;

fn table(entries: &[(&str, Value)]) -> Table {
    entries
        .iter()
        .map(|(key, value)| (String::from(*key), value.clone()))
        .collect()
}

#[test]
fn versions_default_to_one_and_reject_newer_or_bad() {
    let root = Table::new();
    let strict = TreeReader::new(LoadMode::Strict, &root, false);
    assert_eq!(strict.version(&Table::new(), 2), Ok(Some(crate::DEFAULT_TREE_VERSION)));
    assert_eq!(
        strict.version(&table(&[("$version", Value::Integer(2))]), 2),
        Ok(Some(2))
    );
    let newer = strict
        .version(&table(&[("$version", Value::Integer(3))]), 2)
        .expect_err("newer");
    assert_eq!(
        newer.to_string(),
        "$version: version 3 is newer than 2, the newest this build reads."
    );
    let bad = strict
        .version(&table(&[("$version", Value::Integer(-1))]), 2)
        .expect_err("negative");
    assert_eq!(
        bad.to_string(),
        "$version: Expected a non-negative integer, found an integer."
    );
    let lenient = TreeReader::new(LoadMode::Lenient, &root, false);
    assert_eq!(
        lenient.version(&table(&[("$version", Value::Boolean(true))]), 2),
        Ok(None)
    );
}

#[test]
fn unknown_keys_fail_only_strict_reads() {
    let root = Table::new();
    let stored = table(&[
        ("$id", Value::Integer(1)),
        ("$type", Value::String(String::from("T"))),
        ("bogus", Value::Integer(1)),
        ("name", Value::Integer(1)),
    ]);
    let strict = TreeReader::new(LoadMode::Strict, &root, false);
    let error = strict.end_table(&stored, 3, &["name"], true).expect_err("bogus");
    assert_eq!(error.to_string(), "bogus: unknown key.");
    assert!(strict.end_table(&stored, 4, &["name"], true).is_ok());
    let lenient = TreeReader::new(LoadMode::Lenient, &root, false);
    assert!(lenient.end_table(&stored, 1, &["name"], false).is_ok());
}

#[test]
fn dictionary_keys_round_their_rules() {
    assert_eq!(string_key("$$gold").as_deref(), Ok("$gold"));
    assert_eq!(
        string_key("$gold").expect_err("lone").detail(),
        "Dictionary key '$gold' starts with a single '$', which is reserved."
    );
    assert_eq!(integer_key("-1"), Ok(-1));
    assert_eq!(
        integer_key("+2").expect_err("sign").detail(),
        "Dictionary key '+2' is not an integer in canonical decimal form."
    );
    assert!(integer_key("02").is_err());
    assert_eq!(uint64_key("18446744073709551615"), Ok(u64::MAX));
    assert!(uint64_key("+1").is_err());
}
