use super::super::outcomes::Outcome;
use super::*;
use std::{cell::Cell, fs};

const LESS: &str = "src/lib.rs:2:7: replace < with <= in less";

fn entry(package: &str, mutant: &str) -> Entry {
    Entry {
        package: package.to_string(),
        mutant: mutant.to_string(),
        category: Category::Equivalent,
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
fn entries_skip_comments_and_keep_their_four_fields() {
    let text = format!(
        "# header\n\nalpha\t{LESS}\tequivalent\tno caller can observe the order\n\
         beta\t{LESS}\tdevice\tonly the GPU tests reach it\n\
         gamma\t{LESS}\tproduction\tthe clock cannot be injected\n"
    );
    let entries = parse(&text).unwrap();
    assert_eq!(
        entries[0],
        Entry {
            package: "alpha".to_string(),
            mutant: LESS.to_string(),
            category: Category::Equivalent,
            reason: "no caller can observe the order".to_string(),
        }
    );
    let categories: Vec<_> = entries.iter().map(|entry| entry.category).collect();
    assert_eq!(
        categories,
        [Category::Equivalent, Category::Device, Category::Production]
    );
}

#[test]
fn malformed_entries_name_their_line_and_fault() {
    for (text, fault) in [
        (
            format!("alpha\t{LESS}\twhy\n"),
            "line 1: expected a package, a mutant, a category and a reason",
        ),
        (
            format!("alpha\t{LESS}\tequivalent\twhy\textra\n"),
            "line 1: expected a package",
        ),
        (format!("alpha\t{LESS}\tequivalent\t\n"), "line 1: a field is empty"),
        (
            format!(" alpha\t{LESS}\tequivalent\twhy\n"),
            "line 1: a field is empty or has spaces",
        ),
        (
            "alpha\tsrc/lib.rs: replace < with <= in less\tequivalent\twhy\n".to_string(),
            "is not a mutant name",
        ),
        (
            "alpha\tsrc/lib.rs:2:x: replace < with <= in less\tequivalent\twhy\n".to_string(),
            "is not a mutant name",
        ),
        (
            "alpha\tsrc/lib.rs:2:7: \tequivalent\twhy\n".to_string(),
            "a field is empty or has spaces",
        ),
        (
            "alpha\tsrc/lib.rs:2:7:replace\tequivalent\twhy\n".to_string(),
            "is not a mutant name",
        ),
        (
            format!("alpha\t{LESS}\tslow\twhy\n"),
            "line 1: unknown category `slow`; it is one of equivalent, production, device",
        ),
        (
            format!("alpha\t{LESS}\tEquivalent\twhy\n"),
            "line 1: unknown category `Equivalent`",
        ),
        (
            format!("beta\t{LESS}\tequivalent\twhy\nalpha\t{LESS}\tequivalent\twhy\n"),
            "line 2: entries are sorted",
        ),
        (
            format!("alpha\t{LESS}\tequivalent\twhy\nalpha\t{LESS}\tdevice\tagain\n"),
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
fn the_listing_names_each_mutant_of_its_package_and_writes_nothing() {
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
    assert!(
        names.iter().any(|name| name.contains("-> Option<(u8, [u8; 1])>")),
        "{names:?}"
    );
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

fn tested(package: &str, name: &str, summary: &str) -> Outcome {
    Outcome {
        scenario: Scenario::Mutant {
            name: name.to_string(),
            package: package.to_string(),
            file: "src/lib.rs".to_string(),
            function: None,
        },
        summary: summary.to_string(),
    }
}

#[test]
fn a_missed_entry_is_scored_out_and_one_the_tests_catch_is_named() {
    let caught = "src/lib.rs:5:9: replace + with - in add";
    let hung = "src/lib.rs:7:9: replace step with 0";
    let broken = "src/lib.rs:9:9: replace load with None";
    let other = "src/lib.rs:11:9: replace size with 1";
    let entries = [
        Entry {
            category: Category::Device,
            ..entry("alpha", LESS)
        },
        entry("alpha", caught),
        entry("alpha", hung),
        entry("alpha", broken),
    ];
    let mut outcomes = MutationOutcomes {
        total_mutants: 6,
        missed: 2,
        caught: 2,
        timeout: 1,
        unviable: 1,
        outcomes: vec![
            Outcome {
                scenario: Scenario::Baseline,
                summary: "Success".to_string(),
            },
            tested("alpha", LESS, "MissedMutant"),
            tested("alpha", caught, "CaughtMutant"),
            tested("alpha", hung, "Timeout"),
            tested("alpha", broken, "Unviable"),
            tested("alpha", other, "MissedMutant"),
            // The same name under another package is not the entry.
            tested("beta", caught, "CaughtMutant"),
        ],
        ..MutationOutcomes::default()
    };
    let refs: Vec<_> = entries.iter().collect();
    let told_apart = score_out(&mut outcomes, &refs).unwrap();
    assert_eq!(
        told_apart,
        [
            format!("  alpha\t{caught} (caught)"),
            format!("  alpha\t{hung} (timed out)")
        ]
    );
    assert_eq!(outcomes.uncounted, [(LESS.to_string(), Category::Device)]);
    assert_eq!(
        (outcomes.missed, outcomes.caught, outcomes.timeout, outcomes.unviable),
        (1, 2, 1, 1)
    );
}

#[test]
fn a_report_that_counts_fewer_misses_than_it_lists_is_refused() {
    let entries = [entry("alpha", LESS)];
    let mut outcomes = MutationOutcomes {
        total_mutants: 1,
        outcomes: vec![tested("alpha", LESS, "MissedMutant")],
        ..MutationOutcomes::default()
    };
    let error = score_out(&mut outcomes, &[&entries[0]]).unwrap_err();
    assert!(error.contains("lists more missed mutants than it counts"), "{error}");
}
