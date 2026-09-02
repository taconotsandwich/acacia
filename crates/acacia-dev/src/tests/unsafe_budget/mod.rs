use super::*;

const ECS: &str = "acacia-ecs";
const ECS_ROOT: &str = "crates/acacia-ecs/src/lib.rs";

#[test]
fn unsafe_lines_counts_keyword_uses_and_ignores_look_alikes() {
    let source = "\
#![forbid(unsafe_code)]
let unsafely = 1;
unsafe fn raw() {}
fn pair() { unsafe { one() }; unsafe { two() } }
// a comment that spells unsafe counts as well
";
    assert_eq!(unsafe_lines(source), 3);
    assert_eq!(unsafe_lines(""), 0);
}

#[test]
fn test_sources_are_test_directories_and_test_named_files() {
    for path in [
        "crates/acacia-ecs/src/tests/world/mod.rs",
        "crates/acacia-ecs/src/column/byte/tests.rs",
        "crates/acacia-dev/src/verify_steps/managed_tests.rs",
    ] {
        assert!(is_test_source(Path::new(path)), "{path}");
    }
    for path in [
        ECS_ROOT,
        "crates/acacia-ecs/src/query/state.rs",
        "crates/acacia-ecs/src/contests.rs",
    ] {
        assert!(!is_test_source(Path::new(path)), "{path}");
    }
}

#[test]
fn acacia_ecs_crate_root_forbids_unsafe_code() {
    let root = crate::workspace_root().expect("find workspace root");
    let path = root.join(ECS_ROOT);
    let contents = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    assert_eq!(
        contents.lines().next(),
        Some("#![forbid(unsafe_code)]"),
        "{ECS_ROOT} must open with #![forbid(unsafe_code)]"
    );
}

#[test]
fn acacia_ecs_uses_no_unsafe_keyword() {
    let root = crate::workspace_root().expect("find workspace root");
    let sources = crate_rust_sources(&root, ECS).expect("list acacia-ecs Rust sources");
    assert!(
        sources.contains(&PathBuf::from(ECS_ROOT)),
        "the acacia-ecs source enumeration must reach {ECS_ROOT}"
    );
    let counts = unsafe_line_counts(&root, &sources).expect("count unsafe lines in acacia-ecs");
    assert!(
        counts.is_empty(),
        "acacia-ecs forbids unsafe code, so none of its {} Rust sources may spell the keyword:\n{}",
        sources.len(),
        counts
            .iter()
            .map(|(path, lines)| format!("{}: {lines} line(s)", path.display()))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn acacia_ecs_non_test_sources_drop_its_tests_and_benches() {
    let root = crate::workspace_root().expect("find workspace root");
    let sources = crate_rust_sources(&root, ECS).expect("list acacia-ecs Rust sources");
    let non_test = crate_non_test_sources(&root, ECS).expect("list acacia-ecs non-test sources");

    for path in [ECS_ROOT, "crates/acacia-ecs/src/world.rs"] {
        assert!(non_test.contains(&PathBuf::from(path)), "{path}");
    }
    for path in [
        "crates/acacia-ecs/src/column/byte/tests.rs",
        "crates/acacia-ecs/src/tests/world/mod.rs",
        "crates/acacia-ecs/tests/transform_2d.rs",
        "crates/acacia-ecs/benches/ecs_bench.rs",
    ] {
        assert!(
            sources.contains(&PathBuf::from(path)),
            "{path} must stay tracked"
        );
        assert!(!non_test.contains(&PathBuf::from(path)), "{path}");
    }
}
