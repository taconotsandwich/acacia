
use super::*;

fn broad_limits() -> RegistryPreflightLimits {
    RegistryPreflightLimits {
        max_config_bytes: 1_024,
        max_index_bytes: 1_024,
        max_line_bytes: 1_024,
        max_index_files: 8,
        max_entries_per_index: 8,
        max_total_entries: 16,
        max_dependencies_per_entry: 8,
        max_total_dependencies: 16,
    }
}

fn entry(dependencies: usize) -> String {
    let dependencies = (0..dependencies)
        .map(|index| format!("\"dep-{index}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!("{{\"deps\":[{dependencies}]}}")
}

fn joined(entries: &[String]) -> String {
    entries.join("\n")
}

#[test]
fn production_shape_limits_accept_the_reviewed_fixture_shape() {
    let alpha = entry(1);
    let beta = entry(1);
    let shared = joined(&[entry(0), entry(0), entry(0)]);
    let cycle_a = entry(1);
    let cycle_b = entry(1);
    let indexes = [
        ("c11-alpha", alpha.as_bytes()),
        ("c11-beta", beta.as_bytes()),
        ("c11-shared", shared.as_bytes()),
        ("c11-cycle-a", cycle_a.as_bytes()),
        ("c11-cycle-b", cycle_b.as_bytes()),
    ];

    preflight_registry_snapshot(b"[registry]\n", &indexes, PRODUCTION_LIMITS).unwrap();
}

#[test]
fn config_bytes_accept_the_limit_and_reject_the_next_byte() {
    let mut limits = broad_limits();
    limits.max_config_bytes = 4;

    preflight_registry_snapshot(b"abcd", &[], limits).unwrap();
    let error = preflight_registry_snapshot(b"abcde", &[], limits).unwrap_err();
    assert!(error.contains("5 bytes"));
}

#[test]
fn index_bytes_accept_the_limit_and_reject_the_next_byte() {
    let mut limits = broad_limits();
    let line = entry(0);
    limits.max_index_bytes = line.len();
    let exact = [("pkg", line.as_bytes())];
    preflight_registry_snapshot(b"", &exact, limits).unwrap();

    let over = format!("{line}\n");
    let error = preflight_registry_snapshot(b"", &[("pkg", over.as_bytes())], limits).unwrap_err();
    assert!(error.contains("exceeding the"));
}

#[test]
fn line_bytes_accept_the_limit_and_reject_the_next_byte() {
    let mut limits = broad_limits();
    let line = entry(0);
    limits.max_line_bytes = line.len();
    preflight_registry_snapshot(b"", &[("pkg", line.as_bytes())], limits).unwrap();

    let over = format!("{line} ");
    let error = preflight_registry_snapshot(b"", &[("pkg", over.as_bytes())], limits).unwrap_err();
    assert!(error.contains("byte line limit"));
}

#[test]
fn index_file_count_accepts_the_limit_and_rejects_the_next_file() {
    let mut limits = broad_limits();
    limits.max_index_files = 2;
    let exact = [("a", b"".as_slice()), ("b", b"".as_slice())];
    preflight_registry_snapshot(b"", &exact, limits).unwrap();

    let over = [
        ("a", b"".as_slice()),
        ("b", b"".as_slice()),
        ("c", b"".as_slice()),
    ];
    let error = preflight_registry_snapshot(b"", &over, limits).unwrap_err();
    assert!(error.contains("3 index files"));
}

#[test]
fn entry_counts_accept_per_index_and_total_limits_then_reject_next() {
    let mut limits = broad_limits();
    limits.max_entries_per_index = 2;
    limits.max_total_entries = 3;
    let one = entry(0);
    let two = joined(&[entry(0), entry(0)]);
    let exact = [("a", two.as_bytes()), ("b", one.as_bytes())];
    preflight_registry_snapshot(b"", &exact, limits).unwrap();

    let per_index_over = joined(&[entry(0), entry(0), entry(0)]);
    let error =
        preflight_registry_snapshot(b"", &[("a", per_index_over.as_bytes())], limits).unwrap_err();
    assert!(error.contains("per-index limit"));

    let total_over = [("a", two.as_bytes()), ("b", two.as_bytes())];
    let error = preflight_registry_snapshot(b"", &total_over, limits).unwrap_err();
    assert!(error.contains("4 entries"));
}

#[test]
fn dependency_counts_accept_per_entry_and_total_limits_then_reject_next() {
    let mut limits = broad_limits();
    limits.max_dependencies_per_entry = 2;
    limits.max_total_dependencies = 3;
    let two = entry(2);
    let one = entry(1);
    let exact = [("a", two.as_bytes()), ("b", one.as_bytes())];
    preflight_registry_snapshot(b"", &exact, limits).unwrap();

    let per_entry_over = entry(3);
    let error =
        preflight_registry_snapshot(b"", &[("a", per_entry_over.as_bytes())], limits).unwrap_err();
    assert!(error.contains("per-entry limit"));

    let total_over = [("a", two.as_bytes()), ("b", two.as_bytes())];
    let error = preflight_registry_snapshot(b"", &total_over, limits).unwrap_err();
    assert!(error.contains("4 dependencies"));
}

#[test]
fn all_entry_counts_are_bounded_before_json_preflight() {
    let mut limits = broad_limits();
    limits.max_total_entries = 1;
    let error = preflight_registry_snapshot(b"", &[("a", b"not-json\nstill-not-json")], limits)
        .unwrap_err();

    assert!(error.contains("2 entries"));
    assert!(!error.contains("JSON"));
}
