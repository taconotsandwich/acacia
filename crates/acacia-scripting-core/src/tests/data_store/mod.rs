use super::*;

fn make_entry(id: &str) -> DataAssetEntry {
    DataAssetEntry {
        asset_id: id.to_owned(),
        type_name: "TestData".to_owned(),
        type_id: 42,
        payload: b"AVAL payload".to_vec(),
    }
}

#[test]
fn insert_and_get() {
    let mut store = DataAssetStore::new();
    store.insert(make_entry("abc-123"));
    assert!(store.contains("abc-123"));
    assert_eq!(store.get("abc-123").unwrap().type_name, "TestData");
}

#[test]
fn get_missing_returns_none() {
    let store = DataAssetStore::new();
    assert!(store.get("missing").is_none());
}

#[test]
fn remove_entry() {
    let mut store = DataAssetStore::new();
    store.insert(make_entry("abc-123"));
    let removed = store.remove("abc-123");
    assert!(removed.is_some());
    assert!(!store.contains("abc-123"));
}

#[test]
fn remove_missing_returns_none() {
    let mut store = DataAssetStore::new();
    assert!(store.remove("missing").is_none());
}

#[test]
fn len_and_is_empty() {
    let mut store = DataAssetStore::new();
    assert!(store.is_empty());
    assert_eq!(store.len(), 0);
    store.insert(make_entry("a"));
    assert!(!store.is_empty());
    assert_eq!(store.len(), 1);
}

#[test]
fn default_is_empty() {
    let store: DataAssetStore = Default::default();
    assert!(store.is_empty());
}

#[test]
fn registered_data_types_are_exact() {
    let mut store = DataAssetStore::new();
    store.register_type(42, "ManagedStats".to_string());

    assert_eq!(store.registered_type_id("ManagedStats"), Some(42));
    assert_eq!(store.registered_type_id("managedstats"), None);
}
