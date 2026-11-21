use super::*;

#[derive(Default)]
struct FakeGroup {
    ids: Vec<&'static str>,
    setup_values: Vec<u32>,
}

struct FakeBencher;

impl FakeGroup {
    fn bench_function(&mut self, id: &'static str, mut routine: impl FnMut(&mut FakeBencher)) {
        self.ids.push(id);
        routine(&mut FakeBencher);
    }

    fn bench_with_input<T>(
        &mut self,
        id: &'static str,
        input: &T,
        mut routine: impl FnMut(&mut FakeBencher, &T),
    ) {
        self.ids.push(id);
        routine(&mut FakeBencher, input);
    }
}

#[test]
fn case_macros_register_every_literal_id() {
    let mut group = FakeGroup::default();
    criterion_case!(group, "core.single", |_bencher| {});
    criterion_parameterized_cases!(
        group,
        [("core.small", 1_u32), ("core.large", 100_u32)],
        |_bencher, _value| {},
    );
    criterion_parameterized_cases_with_setup!(
        group,
        [("core.setup", 7_u32)],
        |case_group: &mut FakeGroup, &value| case_group.setup_values.push(value),
        |_bencher, _value| {},
    );
    assert_eq!(
        group.ids,
        ["core.single", "core.small", "core.large", "core.setup"]
    );
    assert_eq!(group.setup_values, [7]);
}

#[test]
fn rejects_relative_or_unknown_sample_paths() {
    assert!(validate_sample("sample-core", Path::new("samples/sample-core")).is_err());
    let values = BTreeMap::from([("unknown".to_string(), "/tmp/unknown".to_string())]);
    assert!(validate_keys(&values, &["sample-core"]).is_err());
}

#[test]
fn requires_the_target_sample_set_exactly() {
    let values = BTreeMap::from([
        ("sample-core".to_string(), "/tmp/sample-core".to_string()),
        (
            "sample-3d-minimal".to_string(),
            "/tmp/sample-3d-minimal".to_string(),
        ),
    ]);
    assert!(validate_keys(&values, &["sample-core", "sample-3d-minimal"]).is_ok());
    assert!(validate_keys(&values, &["sample-core"]).is_err());
    assert!(validate_requested_ids(&["sample-core", "sample-core"]).is_err());
}

#[test]
fn accepts_registry_selected_sample_ids_without_an_allowlist() {
    assert!(validate_requested_ids(&["sample-new-workload"]).is_ok());
    let values = BTreeMap::from([(
        "sample-new-workload".to_string(),
        "/tmp/sample-new-workload".to_string(),
    )]);
    assert!(validate_keys(&values, &["sample-new-workload"]).is_ok());
    for id in ["", "../sample", "sample/subdir", "Sample"] {
        assert!(validate_requested_ids(&[id]).is_err(), "{id}");
    }
}
