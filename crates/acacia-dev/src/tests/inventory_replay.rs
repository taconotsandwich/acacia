fn recorded_names<'a>(
    recorded: &'a inventories::Shard,
    key: &inventories::InventoryKey,
) -> Option<&'a Vec<String>> {
    recorded.get(key).or_else(|| {
        recorded.get(&inventories::InventoryKey {
            host: None,
            ..key.clone()
        })
    })
}

#[test]
fn declared_libtest_suites_carry_their_recorded_inventories() {
    let recorded = inventories::recorded().expect("checked-in inventories parse");
    let mut checked = 0usize;
    for step in VerifyTier::AllAvailable.steps() {
        let Some(target) = step.evidence_policy.libtest_target() else {
            continue;
        };
        for suite in &target.required_suites {
            let target_key = suite.target.descriptor();
            for (host, outcome) in suite.expectations.values() {
                let Some(outcome) = outcome else {
                    continue;
                };
                let key = inventories::InventoryKey {
                    step_id: step.id.as_str().to_owned(),
                    package: suite.package.to_owned(),
                    target_key: target_key.clone(),
                    host: Some(host.to_owned()),
                };
                let Some(names) = recorded_names(recorded, &key) else {
                    continue;
                };
                checked += 1;
                assert!(
                    outcome.passed_inventory.as_ref() == Some(names),
                    "step `{}` target `{}` does not carry exactly its recorded passed inventory for host `{host}`",
                    step.id.as_str(),
                    suite.descriptor()
                );
            }
        }
    }
    assert!(checked > 0, "the live catalog contains no recorded libtest suite");
}
