use super::*;

#[test]
fn list_cases_keep_their_declared_order_and_argument_values() {
    let mut cases: Cases = serde_json::from_str(r#"["fixture.second","fixture.first"]"#).unwrap();
    assert_eq!(&*cases, &["fixture.second", "fixture.first"]);
    assert_eq!((&cases).into_iter().count(), 2);
    let arguments = vec!["operation".into(), "--count=2".into()];
    assert_eq!(cases.arguments(&arguments).unwrap(), arguments);
    cases.push("fixture.third".into());
    assert_eq!(
        serde_json::to_string(&cases).unwrap(),
        r#"["fixture.second","fixture.first","fixture.third"]"#
    );
    assert!(Cases::default().is_empty());
}

#[test]
fn parameterized_cases_derive_ids_and_supply_one_structured_argument() {
    let cases: Cases = serde_json::from_str(
        r#"{
        "fixture.second":{"mode":"warm","workers":2},
        "fixture.first":{"mode":"cold","nested":[true,1,"text"]}
    }"#,
    )
    .unwrap();
    assert_eq!(&*cases, &["fixture.first", "fixture.second"]);
    let arguments = cases
        .arguments(&["operation".into(), "{cases}".into(), "--flag".into()])
        .unwrap();
    assert_eq!(arguments[0], "operation");
    assert_eq!(arguments[2], "--flag");
    let parameters: Value = serde_json::from_str(&arguments[1]).unwrap();
    assert_eq!(parameters["fixture.second"]["workers"], 2);
    assert_eq!(parameters["fixture.first"]["nested"][0], true);
    let persisted: Value = serde_json::from_str(&serde_json::to_string(&cases).unwrap()).unwrap();
    assert_eq!(persisted, parameters);
    let restored: Cases = serde_json::from_value(persisted).unwrap();
    assert_eq!(restored, cases);
}

#[test]
fn case_parameters_require_an_exact_used_placeholder() {
    let ids = Cases::from(vec!["fixture.case".into()]);
    assert!(
        ids.arguments(&["{cases}".into()])
            .unwrap_err()
            .contains("parameter map")
    );
    let parameters: Cases = serde_json::from_str(r#"{"fixture.case":{"mode":"cold"}}"#).unwrap();
    assert!(
        parameters
            .arguments(&["operation".into()])
            .unwrap_err()
            .contains("unused")
    );
    assert!(
        parameters
            .arguments(&["--cases={cases}".into()])
            .unwrap_err()
            .contains("entire")
    );
}

#[test]
fn parameter_map_ids_cannot_silently_diverge_through_mutation() {
    let mut cases: Cases = serde_json::from_str(r#"{"fixture.case":{"mode":"cold"}}"#).unwrap();
    cases.push("unconfigured.case".into());
    assert!(
        cases
            .arguments(&["{cases}".into()])
            .unwrap_err()
            .contains("ids differ")
    );
    assert!(
        serde_json::to_string(&cases)
            .unwrap_err()
            .to_string()
            .contains("ids differ")
    );
}

#[test]
fn parameter_maps_round_trip_through_toml() {
    #[derive(Deserialize, Serialize)]
    struct Fixture {
        cases: Cases,
    }
    let fixture: Fixture = toml::from_str(
        r#"
[cases."fixture.case"]
mode = "prepared"
workers = 3
"#,
    )
    .unwrap();
    let encoded = toml::to_string(&fixture).unwrap();
    let restored: Fixture = toml::from_str(&encoded).unwrap();
    assert_eq!(fixture.cases, restored.cases);
}
