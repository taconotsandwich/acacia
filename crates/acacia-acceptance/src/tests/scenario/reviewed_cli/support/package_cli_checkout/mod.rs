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

#[test]
fn checkout_locks_are_exactly_one_empty_file_per_reviewed_package() {
    let locks = tempfile::tempdir().unwrap();
    fs::write(locks.path().join("alpha.lock"), b"").unwrap();
    require_exact_checkout_locks(locks.path(), ["alpha"].into_iter()).unwrap();

    let error = require_exact_checkout_locks(locks.path(), ["alpha", "beta"].into_iter())
        .expect_err("a missing reviewed checkout lock must fail");
    assert!(error.contains("CLI checkout locks differ"), "{error}");

    fs::write(locks.path().join("alpha.lock"), b"held").unwrap();
    let error = require_exact_checkout_locks(locks.path(), ["alpha"].into_iter())
        .expect_err("a checkout lock with content must fail");
    assert!(error.contains("is not empty"), "{error}");
}

#[test]
fn reviewed_checkout_root_requires_the_lock_directory() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(acacia_paths::project_packages_dir(root.path()).join("alpha")).unwrap();
    let mut lockfile = Lockfile::new();
    lockfile.packages.push(acacia_pkg::lockfile::LockfileEntry {
        name: "alpha".to_owned(),
        version: "1.0.0".to_owned(),
        source: String::new(),
        commit: "a".repeat(40),
        dependencies: Vec::new(),
    });

    let error = inspect_checkouts(root.path(), &lockfile)
        .expect_err("a reviewed checkout root without its locks must fail");
    assert!(error.contains("has no `.locks` directory"), "{error}");
}
