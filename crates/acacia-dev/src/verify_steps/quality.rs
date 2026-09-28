pub(crate) fn quality_steps() -> Vec<Step> {
    let mut steps = crate::formal::formal_reachability_steps();
    steps.extend(crate::formal::formal_structure_steps());
    steps.extend([
        classification_kani_step(),
        quality_toolchain_pin_step(),
        quality_dependency_contract_step(),
        quality_managed_abi_contract_step(),
        quality_runtime_clean_warnings_step(),
        quality_editor_warnings_step(),
        quality_machete_step(),
        quality_copyleft_step(),
        quality_deny_step(),
        quality_coverage_floor_step(),
        quality_mutation_score_step(),
        quality_nativeaot_link_step(),
    ]);
    steps
}

// Explicit soundness validation runs on the host with the pinned Miri toolchain.
pub(crate) fn soundness_steps() -> Vec<Step> {
    vec![soundness_miri_script_rs_step()]
}

fn soundness_miri_script_rs_step() -> Step {
    Step::command(
        "soundness.miri-script-rs",
        "miri interpretation of the script dispatch suites",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "miri"],
    )
    .no_cache()
    .requiring_host(HostPlatform::LinuxX86_64)
    .with_timeout(Duration::from_secs(3_600))
}

fn quality_toolchain_pin_step() -> Step {
    Step::command(
        "quality.toolchain-pins",
        "active Rust and .NET toolchain pins",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "check", "toolchain"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(300))
}

fn quality_dependency_contract_step() -> Step {
    nextest_step(
        "quality.dependency-contract",
        "workspace dependency boundary contract",
        vec![
            "nextest",
            "run",
            "-p",
            "acacia-dev",
            "--test",
            "dependency_contract",
        ],
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("dependency_contract"),
        )],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(300))
}

fn quality_managed_abi_contract_step() -> Step {
    nextest_step(
        "quality.managed-abi-contract",
        "managed ABI generated-artifact parity",
        vec![
            "nextest",
            "run",
            "-p",
            "acacia-bindgen",
            "--test",
            "managed_abi_contract",
        ],
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-bindgen",
            CargoTestTarget::IntegrationTest("managed_abi_contract"),
        )],
    )
    .with_timeout(Duration::from_secs(300))
}

fn quality_runtime_clean_warnings_step() -> Step {
    Step::command(
        "quality.warnings-runtime-clean",
        "runtime and game package warnings",
        "just",
        vec!["warnings-runtime"],
    )
    .no_cache()
    .with_timeout(Duration::from_secs(1_800))
}

fn quality_editor_warnings_step() -> Step {
    Step::command(
        "quality.warnings-editor",
        "editor warnings",
        "just",
        vec!["warnings-editor"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(1_800))
}

fn quality_machete_step() -> Step {
    Step::command(
        "quality.cargo-machete",
        "cargo-machete unused-dependency gate",
        "just",
        vec!["machete"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(300))
}

/// The gate `cargo-deny` cannot be: it reads the dependency graph the player
/// actually links, and knows which permissively licensed crates bind copyleft
/// native libraries.
fn quality_copyleft_step() -> Step {
    Step::command(
        "quality.engine-copyleft",
        "shipped player copyleft gate",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "copyleft"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
}

fn quality_deny_step() -> Step {
    Step::command(
        "quality.cargo-deny",
        "cargo-deny supply-chain policy",
        "just",
        vec!["deny"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
}

// The coverage floor ratchets how much of the workspace the tests actually reach, and it is only
// a gate when the verifier runs it. The step's budget is twice the 1440-second measured run of the
// instrumented workspace.
fn quality_coverage_floor_step() -> Step {
    Step::command(
        "quality.coverage-floor",
        "ratcheted workspace line-coverage floor",
        "just",
        vec!["coverage-check"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(2_880))
}

// The whole-workspace mutation sweep is an overnight run, so the gate uses a fixed scope that
// fits a tier's budget and can be widened as that budget allows.
fn quality_mutation_score_step() -> Step {
    Step::command(
        "quality.mutation-score",
        "ratcheted mutation-score floor for the pinned render scope",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "mutants", "render"],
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
        vec!["run", "-p", "acacia-dev", "--", "check", "nativeaot"],
    )
    .no_cache()
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(1_800))
}

fn classification_kani_step() -> Step {
    Step::command(
        "kani.classification",
        "bounded activity, tags, layers and editor proofs",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "kani"],
    )
    .with_evidence(EvidencePolicy::KaniProof)
    .producing_workspace_evidence(crate::kani::ARTIFACT)
    .requiring_host(HostPlatform::UnixDesktop)
    .no_cache()
    .with_timeout(Duration::from_secs(14_400))
}
