
use super::*;

fn identity(commit: &str) -> CheckoutIdentity {
    CheckoutIdentity {
        version: "1.0.0".to_owned(),
        commit: commit.to_owned(),
        release_marker: "alpha 1.0.0\n".to_owned(),
        dependencies: Vec::new(),
        files_read_only: true,
    }
}

#[test]
fn duplicate_logical_checkout_names_are_rejected() {
    let mut checkouts = BTreeMap::new();
    insert_unique_checkout(&mut checkouts, "alpha".to_owned(), identity("first"))
        .expect("first logical checkout must insert");
    let error = insert_unique_checkout(&mut checkouts, "alpha".to_owned(), identity("second"))
        .expect_err("duplicate logical checkout must fail");
    assert!(error.contains("repeats logical package `alpha`"), "{error}");
}

#[test]
fn checkout_directory_collection_stops_at_expected_count_plus_one() {
    let root = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        fs::write(root.path().join(name), b"x").unwrap();
    }
    let error = read_bounded_directory(root.path(), 2, "checkout control").unwrap_err();
    assert!(error.contains("more than the exact 2-entry bound"));
}
