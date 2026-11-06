use super::*;

#[test]
fn target_environment_contains_only_declared_samples() {
    let target = BenchmarkTarget {
        id: "target".to_string(),
        owner: "core".to_string(),
        runner: "cargo-criterion".to_string(),
        package: Some("package".to_string()),
        bench: Some("bench".to_string()),
        features: Vec::new(),
        project: None,
        filter: None,
        samples: vec!["sample-core".to_string()],
        capabilities: Vec::new(),
        cases: vec!["core.case".to_string()],
    };
    let available = BTreeMap::from([
        (
            "sample-core".to_string(),
            "/samples/sample-core".to_string(),
        ),
        (
            "sample-3d-minimal".to_string(),
            "/samples/sample-3d-minimal".to_string(),
        ),
    ]);
    let json = target_sample_json(&target, &available).unwrap();
    let values: BTreeMap<String, String> = serde_json::from_str(&json).unwrap();
    assert_eq!(
        values,
        BTreeMap::from([(
            "sample-core".to_string(),
            "/samples/sample-core".to_string()
        )])
    );
}
