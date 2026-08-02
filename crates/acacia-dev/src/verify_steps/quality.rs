pub(crate) fn quality_steps() -> Vec<Step> {
    let mut steps = crate::formal::formal_reachability_steps();
    steps.extend(crate::formal::formal_structure_steps());
    steps.extend([
        quality_toolchain_pin_step(),
        quality_dependency_contract_step(),
        quality_managed_abi_contract_step(),
        quality_runtime_clean_warnings_step(),
        quality_runtime_ratchet_warnings_step(),
        quality_editor_warnings_step(),
        quality_machete_step(),
        quality_deny_step(),
        quality_nativeaot_link_step(),
    ]);
    steps
}

fn quality_toolchain_pin_step() -> Step {
    Step::command(
        "quality.toolchain-pins",
        "active Rust and .NET toolchain pins",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "toolchain-check"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(300))
}

fn quality_dependency_contract_step() -> Step {
    libtest_step(
        "quality.dependency-contract",
        "workspace dependency boundary contract",
        vec!["test", "-p", "acacia-dev", "--test", "dependency_contract"],
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("dependency_contract"),
        vec![
            "editor_mcp_tests_request_only_the_fixture_editor_feature",
            "runtime_facing_crates_exclude_the_editor",
        ],
        9,
    )
    .with_passed_inventory_digest(
        "17baabe6397cc97f6537839240f1fb9afdb7ebae46822bdb4519d96155afbc3a",
    )],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(300))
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
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-bindgen",
            CargoTestTarget::IntegrationTest("managed_abi_contract"),
        vec![
            "checked_in_managed_abi_matches_descriptors_and_retained_exports",
            "signature_validator_rejects_same_width_calling_convention_drift",
        ],
        13,
    )
    .with_passed_inventory_digest(
        "3af7796968956cc6c29e712e2339fc9c58db4389dc062ee6f55e5adde971815a",
    )],
    )
    .with_timeout(Duration::from_secs(300))
}

fn quality_runtime_clean_warnings_step() -> Step {
    Step::command(
        "quality.warnings-runtime-clean",
        "runtime and game clean-package warnings",
        "cargo",
        crate::warnings::runtime_clean_clippy_args(),
    )
    .no_cache()
    .with_timeout(Duration::from_secs(1_800))
}

fn quality_runtime_ratchet_warnings_step() -> Step {
    Step::command(
        "quality.warnings-runtime-ratchet",
        "runtime and game deferred-warnings ratchet",
        "cargo",
        crate::warnings::runtime_dirty_clippy_args(),
    )
    .no_cache()
    .with_timeout(Duration::from_secs(1_800))
}

fn quality_editor_warnings_step() -> Step {
    Step::command(
        "quality.warnings-editor",
        "editor warnings",
        "cargo",
        crate::warnings::editor_clippy_args(),
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(1_800))
}

fn quality_machete_step() -> Step {
    Step::command(
        "quality.cargo-machete",
        "cargo-machete unused-dependency gate",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "machete"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(300))
}

fn quality_deny_step() -> Step {
    Step::command(
        "quality.cargo-deny",
        "cargo-deny supply-chain policy",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "deny"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
}

fn quality_nativeaot_link_step() -> Step {
    Step::command(
        "quality.nativeaot-link",
        "NativeAOT compile-and-link of the managed boundary",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "nativeaot-link"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(1_800))
}
