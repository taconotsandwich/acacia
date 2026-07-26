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
    libtest_step(
        "quality.dependency-contract",
        "workspace dependency boundary contract",
        vec!["test", "-p", "acacia-dev", "--test", "dependency_contract"],
        None,
        vec![],
        1,
    )
    .with_timeout(Duration::from_secs(120))
}

fn quality_managed_abi_contract_step() -> Step {
    libtest_step(
        "quality.managed-abi-contract",
        "managed ABI generated-artifact parity",
        vec![
            "test",
            "-p",
            "acacia-bindgen",
            "--test",
            "managed_abi_contract",
        ],
        None,
        vec![
            "checked_in_managed_abi_matches_descriptor_manifest",
            "signature_validator_rejects_same_width_calling_convention_drift",
        ],
        2,
    )
    .with_timeout(Duration::from_secs(300))
}

fn quality_warnings_step() -> Step {
    Step::command(
        "quality.warnings-ratchet",
        "clippy warnings ratchet",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "warnings"],
    )
    .with_timeout(Duration::from_secs(1_800))
}

fn quality_machete_step() -> Step {
    Step::command(
        "quality.cargo-machete",
        "cargo-machete unused-dependency gate",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "machete"],
    )
    .with_timeout(Duration::from_secs(300))
}

fn quality_deny_step() -> Step {
    Step::command(
        "quality.cargo-deny",
        "cargo-deny supply-chain policy",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "deny"],
    )
    .with_timeout(Duration::from_secs(600))
}
