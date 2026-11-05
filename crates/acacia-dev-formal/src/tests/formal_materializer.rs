#[test]
fn formal_maintenance_steps_are_absent_from_test_bearing_projection() {
    let projection = formal::live_projection().unwrap();

    let step_ids = acacia_dev_catalog::step_catalog::live_catalog_steps()
        .into_iter()
        .map(|step| step.id)
        .filter(|id| id.starts_with("formal."))
        .collect::<Vec<_>>();
    assert!(step_ids.iter().any(|id| id == "formal.structure-gate"));
    for step_id in step_ids {
        assert!(
            projection.verifier_step(&step_id).is_none(),
            "{step_id} is maintenance, not test evidence"
        );
    }
}

#[test]
fn formal_materialize_rejects_every_caller_supplied_output_path() {
    for arguments in [
        vec!["Cargo.toml".to_owned(), "Cargo.lock".to_owned()],
        vec![
            formal::FORMAL_CATALOG_ARTIFACT.to_owned(),
            formal::FORMAL_INVENTORY_ARTIFACT.to_owned(),
        ],
    ] {
        let error = formal::materialize(arguments).unwrap_err();
        assert!(error.contains("accepts no paths"), "{error}");
    }
}
