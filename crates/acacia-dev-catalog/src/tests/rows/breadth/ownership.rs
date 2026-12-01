use super::*;
use crate::cargo_selection::selects_test;

#[test]
fn exact_gpu_exclusion_preserves_cpu_prefix_siblings_and_runner_options() {
    let original = ["test", "-p", "fixture", "--lib", "--", "--test-threads=1"];
    let args = exclude(&original, &BTreeSet::from(["tests::device".to_owned()])).unwrap();
    let selection = command_selection(&args).unwrap();
    assert!(!selects_test(&selection, "tests::device"));
    assert!(selects_test(&selection, "tests::device_layout"));
    assert!(selects_test(&selection, "cpu::tests::device"));
    assert!(args.contains(&"--test-threads=1"));
}

#[test]
fn exclusions_do_not_reinterpret_existing_substring_selection() {
    let names = BTreeSet::from(["tests::device".to_owned()]);
    assert!(exclude(&["test", "-p", "fixture", "--", "tests::"], &names).is_err());
    assert!(exclude(&["test", "-p", "fixture", "--", "--skip", "other::"], &names).is_err());
}

#[test]
fn another_targets_cpu_name_and_unknown_module_stay_protected() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("lib.rs");
    let libraries = MacroLibraries::default();
    std::fs::write(&root, "#[test] fn device() {} mod cpu {}\n").unwrap();
    assert!(possibly_contains_test(&root, "device", &libraries).unwrap());
    assert!(possibly_contains_test(&root, "cpu::device", &libraries).unwrap());
    assert!(!possibly_contains_test(&root, "gpu::device", &libraries).unwrap());
    std::fs::write(&root, "opaque!();\n").unwrap();
    assert!(possibly_contains_test(&root, "gpu::device", &libraries).is_err());
}

#[test]
fn canonical_selection_union_keeps_gpu_owner_and_uncovered_cpu_cases() {
    let original = ["test", "-p", "fixture"];
    let names = ["gpu::device", "gpu::device_layout", "cpu::parse"];
    let named_args = ["test", "-p", "fixture", "--", "gpu::device", "--exact"];
    let named = command_selection(&named_args).unwrap();
    let args = exclude(&original, &BTreeSet::from(["gpu::device".to_owned()])).unwrap();
    let before = command_selection(&original).unwrap();
    let after = command_selection(&args).unwrap();
    for name in names {
        assert_eq!(
            selects_test(&before, name),
            selects_test(&named, name) || selects_test(&after, name)
        );
        assert!(!(selects_test(&named, name) && selects_test(&after, name)));
    }
}

#[test]
fn an_owner_covers_a_source_only_on_the_hosts_where_it_runs() {
    let linux = BTreeSet::from(["linux-x86_64"]);
    assert!(covered(&linux, Host::PerHost, "linux-x86_64"));
    assert!(covered(&linux, Host::MacOsAarch64, "linux-x86_64"));
    assert!(!covered(&linux, Host::PerHost, "any"));
    assert!(covered(
        &BTreeSet::from(["linux-x86_64", "macos-aarch64"]),
        Host::PerHost,
        "any"
    ));
    assert!(!covered(&linux, Host::AnyDevOnlyHost, "any"));
    assert!(covered(&BTreeSet::from(["dev-only-host"]), Host::AnyDevOnlyHost, "any"));
    assert!(covered(&BTreeSet::from(["dev-only-host"]), Host::DevOnlyHost, "any"));
}
