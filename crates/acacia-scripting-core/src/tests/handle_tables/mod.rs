use super::*;

#[test]
fn insert_or_error_returns_a_live_id_for_the_stored_value() {
    let table = SyncHandleTable::<String>::new();

    let id = table.insert_or_error(String::from("mesh"), "mesh handles exhausted");

    assert_ne!(id, 0);
    assert_eq!(table.get_cloned(id), Some(String::from("mesh")));
    assert_eq!(table.remove(id), Some(String::from("mesh")));
    assert_eq!(table.get_cloned(id), None);
}
