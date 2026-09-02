pub(crate) fn quality_steps() -> Vec<Step> {
    let mut steps = crate::formal::formal_reachability_steps();
    steps.extend(crate::formal::formal_structure_steps());
    steps.extend([
        quality_toolchain_pin_step(),
        quality_dependency_contract_step(),
        quality_managed_abi_contract_step(),
        quality_runtime_clean_warnings_step(),
        quality_editor_warnings_step(),
        quality_machete_step(),
        quality_deny_step(),
        quality_coverage_floor_step(),
        quality_mutation_score_step(),
        quality_nativeaot_link_step(),
    ]);
    steps
}

// Advisory soundness probes: they interpret code the compiler cannot check and
// report what they find. Nothing here is a gate, so the group is extended only
// into `all_steps`, where a step the host cannot satisfy is tolerated. Adding a
// member to `quality_steps` instead would make it a tier gate on Mac and Linux
// both, which is the opposite of what these steps are for.
pub(crate) fn soundness_steps() -> Vec<Step> {
    vec![soundness_miri_script_rs_step()]
}

// Miri interprets the script dispatch suites and reports the aliasing
// violations a native run tolerates in silence. The subcommand always exits 0,
// so this step reports rather than gates; it is pinned to Linux because that is
// where the nightly Miri toolchain is provisioned, and the budget is an hour
// because interpretation runs orders of magnitude slower than the native suite.
fn soundness_miri_script_rs_step() -> Step {
    Step::command(
        "soundness.miri-script-rs",
        "advisory miri interpretation of the script dispatch suites",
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
            CargoTestTarget::IntegrationTest("dependency_contract")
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
            CargoTestTarget::IntegrationTest("managed_abi_contract"))
    ],
    )
    .with_timeout(Duration::from_secs(300))
}

fn quality_runtime_clean_warnings_step() -> Step {
    Step::command(
        "quality.warnings-runtime-clean",
        "runtime and game package warnings",
        "cargo",
        crate::warnings::runtime_clean_clippy_args(),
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

// The coverage floor ratchets how much of the workspace the tests actually reach, and it is only
// a gate when the verifier runs it. The step's budget is twice the 1440-second measured run of the
// instrumented workspace.
fn quality_coverage_floor_step() -> Step {
    Step::command(
        "quality.coverage-floor",
        "ratcheted workspace line-coverage floor",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "coverage", "--check"],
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
        vec!["run", "-p", "acacia-dev", "--", "mutants"],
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
