pub(crate) fn quality_steps() -> Vec<Step> {
    vec![
        quality_dependency_contract_step(),
        quality_managed_abi_contract_step(),
        quality_warnings_step(),
        quality_machete_step(),
        quality_deny_step(),
    ]
}

fn quality_dependency_contract_step() -> Step {
    Step::command(
        "workspace dependency boundary contract",
        "cargo",
        vec!["test", "-p", "acacia-dev", "--test", "dependency_contract"],
    )
    .with_timeout(Duration::from_secs(120))
}

fn quality_managed_abi_contract_step() -> Step {
    Step::command(
        "managed ABI generated-artifact parity",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-bindgen",
            "--test",
            "managed_abi_contract",
        ],
    )
    .with_timeout(Duration::from_secs(300))
}

fn quality_warnings_step() -> Step {
    Step::command(
        "clippy warnings ratchet",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "warnings"],
    )
    .with_timeout(Duration::from_secs(1_800))
}

fn quality_machete_step() -> Step {
    Step::command(
        "cargo-machete unused-dependency gate",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "machete"],
    )
    .with_timeout(Duration::from_secs(300))
}

fn quality_deny_step() -> Step {
    Step::command(
        "cargo-deny supply-chain policy",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "deny"],
    )
    .with_timeout(Duration::from_secs(600))
}
