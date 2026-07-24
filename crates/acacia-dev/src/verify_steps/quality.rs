pub(crate) fn quality_steps() -> Vec<Step> {
    vec![quality_dependency_contract_step()]
}

fn quality_dependency_contract_step() -> Step {
    Step::command(
        "workspace dependency boundary contract",
        "cargo",
        vec!["test", "-p", "acacia-dev", "--test", "dependency_contract"],
    )
    .with_timeout(Duration::from_secs(120))
}
