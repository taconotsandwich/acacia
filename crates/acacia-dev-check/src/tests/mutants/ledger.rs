use super::*;
use std::{cell::Cell, fs, process::Command};

const LESS: &str = "src/lib.rs:2:7: replace < with <= in less";

fn entry(package: &str, mutant: &str) -> Entry {
    Entry {
        package: package.to_string(),
        mutant: mutant.to_string(),
        reason: "why".to_string(),
    }
}

fn listed(mutants: &[(&str, &str)]) -> Vec<u8> {
    let mutants: Vec<_> = mutants
        .iter()
        .map(|(package, name)| serde_json::json!({ "package": package, "name": name, "genre": "FnValue" }))
        .collect();
    serde_json::to_vec(&mutants).unwrap()
}

#[test]
fn entries_skip_comments_and_keep_their_three_fields() {
    let text = format!("# header\n\nalpha\t{LESS}\tno caller can observe the order\n");
    assert_eq!(
        parse(&text).unwrap(),
        [Entry {
            package: "alpha".to_string(),
            mutant: LESS.to_string(),
            reason: "no caller can observe the order".to_string(),
        }]
    );
}

#[test]
fn malformed_entries_name_their_line_and_fault() {
    for (text, fault) in [
        (
            format!("alpha\t{LESS}\n"),
            "line 1: expected a package, a mutant and a reason",
        ),
        (format!("alpha\t{LESS}\twhy\textra\n"), "line 1: expected a package"),
        (format!("alpha\t{LESS}\t\n"), "line 1: a field is empty"),
        (
            format!(" alpha\t{LESS}\twhy\n"),
            "line 1: a field is empty or has spaces",
        ),
        (
            "alpha\tsrc/lib.rs: replace < with <= in less\twhy\n".to_string(),
            "is not a mutant name",
        ),
        (
            "alpha\tsrc/lib.rs:2:x: replace < with <= in less\twhy\n".to_string(),
            "is not a mutant name",
        ),
        (
            "alpha\tsrc/lib.rs:2:7: \twhy\n".to_string(),
            "a field is empty or has spaces",
        ),
        (
            "alpha\tsrc/lib.rs:2:7:replace\twhy\n".to_string(),
            "is not a mutant name",
        ),
        (
            format!("beta\t{LESS}\twhy\nalpha\t{LESS}\twhy\n"),
            "line 2: entries are sorted",
        ),
        (
            format!("alpha\t{LESS}\twhy\nalpha\t{LESS}\tagain\n"),
            "line 2: entries are sorted",
        ),
    ] {
        let error = parse(&text).unwrap_err();
        assert!(error.contains(fault), "{text:?}: expected {fault:?} in {error:?}");
    }
}

#[test]
fn an_entry_for_no_workspace_package_fails_every_run() {
    let entries = [entry("alpha", LESS), entry("gone", LESS)];
    let error = applicable(&entries, &["alpha".to_string()], &[], |_| panic!("nothing to list")).unwrap_err();
    assert!(error.contains("names packages the workspace does not have"), "{error}");
    assert!(error.contains("gone\tsrc/lib.rs:2:7"), "{error}");
    assert!(!error.contains("alpha"), "{error}");
}

#[test]
fn packages_without_entries_list_nothing() {
    let entries = [entry("alpha", LESS)];
    let members = ["alpha".to_string(), "beta".to_string()];
    let scoped = applicable(&entries, &members, &["beta".to_string()], |_| panic!("nothing to list")).unwrap();
    assert!(scoped.is_empty());
}

#[test]
fn live_entries_of_the_run_are_left_out_and_others_wait_for_their_package() {
    let entries = [entry("alpha", LESS), entry("beta", LESS)];
    let members = ["alpha".to_string(), "beta".to_string()];
    let asked = Cell::new(false);
    let scoped = applicable(&entries, &members, &["alpha".to_string()], |packages| {
        assert_eq!(packages, ["alpha"]);
        asked.set(true);
        Ok(listed(&[
            ("alpha", LESS),
            ("alpha", "src/lib.rs:2:7: replace < with > in less"),
        ]))
    })
    .unwrap();
    assert!(asked.get());
    assert_eq!(scoped, [&entries[0]]);
}

#[test]
fn every_stale_entry_is_named_before_the_run() {
    let moved = "src/lib.rs:9:7: replace < with <= in less";
    let entries = [entry("alpha", LESS), entry("alpha", moved), entry("beta", LESS)];
    let members = ["alpha".to_string(), "beta".to_string()];
    let packages = ["alpha".to_string(), "beta".to_string()];
    // A name counts only under its own package.
    let error = applicable(&entries, &members, &packages, |_| {
        Ok(listed(&[("alpha", LESS), ("beta", moved)]))
    })
    .unwrap_err();
    assert!(error.contains("names mutants their packages no longer have"), "{error}");
    assert!(error.contains(&format!("alpha\t{moved}")), "{error}");
    assert!(error.contains(&format!("beta\t{LESS}")), "{error}");
    assert!(!error.contains(&format!("alpha\t{LESS}")), "{error}");
}

#[test]
fn a_ledgered_name_leaves_out_exactly_its_mutant_from_a_real_listing() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = 'ledger-fixture'\nversion = '0.1.0'\nedition = '2021'\n[workspace]\n",
    )
    .unwrap();
    fs::write(
        root.join("src/lib.rs"),
        "pub fn less(a: u32, b: u32) -> bool {\n    a < b\n}\npub fn named() -> Option<(u8, [u8; 1])> {\n    \
         Some((1, [2]))\n}\n",
    )
    .unwrap();
    fs::write(root.join("mutants.toml"), "").unwrap();

    let all: Vec<Listed> = serde_json::from_slice(&list(root, &["ledger-fixture".to_string()]).unwrap()).unwrap();
    let names: Vec<_> = all.iter().map(|mutant| mutant.name.as_str()).collect();
    assert!(names.contains(&LESS), "{names:?}");
    assert!(all.iter().all(|mutant| mutant.package == "ledger-fixture"));
    let tricky = *names
        .iter()
        .find(|name| name.contains("-> Option<(u8, [u8; 1])>"))
        .expect("a name with regex syntax in it");

    for left_out in [LESS, tricky] {
        let output = Command::new("cargo")
            .current_dir(root)
            .args(["mutants", "--config", "mutants.toml", "--list", "--exclude-re"])
            .arg(anchored(left_out))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let kept: Vec<_> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        let expected: Vec<_> = names
            .iter()
            .filter(|name| **name != left_out)
            .map(|name| name.to_string())
            .collect();
        assert_eq!(kept, expected);
    }
    let mut tree: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    tree.sort();
    assert_eq!(
        tree,
        ["Cargo.toml", "mutants.toml", "src"],
        "listing writes nothing into the tree"
    );
}
