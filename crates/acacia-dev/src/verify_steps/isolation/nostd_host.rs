use std::time::Duration;

use super::libtest_step;
use crate::cargo_target::CargoTestTarget;
use crate::verify::{EvidencePolicy, HostPlatform, LibtestSelection, LibtestSuite, Step};

const NOSTD_HOST_DESKTOP_OUT: &str = "target/acacia-dev/nostd-host/desktop";
const NOSTD_HOST_DESKTOP_RECEIPT: &str =
    "target/acacia-dev/nostd-host/desktop/receipt.txt";
const NOSTD_HOST_BARE_OUT: &str = "target/acacia-dev/nostd-host/bare";
const NOSTD_HOST_BARE_RECEIPT: &str = "target/acacia-dev/nostd-host/bare/receipt.txt";
const NOSTD_HOST_BARE_STATICLIB: &str =
    "target/acacia-dev/nostd-host/bare/staged/libacacia_host.a";

pub(super) fn engine_no_std_steps() -> Vec<Step> {
    vec![
        Step::command(
            "isolation.engine-no-std-aarch64-check",
            "engine no_std aarch64 check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia",
                "-p",
                "acacia-script-rs",
                "-p",
                "acacia-scripting-core",
                "-p",
                "acacia-dylib",
                "-p",
                "acacia-boot",
                "-p",
                "acacia-boot-linkcheck",
                "--no-default-features",
                "--features",
                "acacia-script-rs/plugin,acacia-boot/bare",
                "--target",
                "aarch64-unknown-none",
                "-j4",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
        libtest_step(
            "isolation.engine-no-std-bare-linkcheck",
            "engine no_std bare linkcheck",
            vec![
                "test",
                "-p",
                "acacia-boot-linkcheck",
                "--features",
                "bare",
                "--test",
                "bare_link",
                "-j4",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-boot-linkcheck",
                CargoTestTarget::IntegrationTest("bare_link"),
            )],
        )
        .with_timeout(Duration::from_secs(900)),
        libtest_step(
            "isolation.engine-no-std-qemu-boot",
            "engine no_std QEMU boot",
            vec![
                "test",
                "-p",
                "acacia-boot-linkcheck",
                "--features",
                "bare",
                "--test",
                "qemu_boot",
                "-j4",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-boot-linkcheck",
                CargoTestTarget::IntegrationTest("qemu_boot"),
            )
            .unix_only()],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(900)),
        libtest_step(
            "isolation.engine-no-std-desktop-probe",
            "engine no_std desktop probe",
            vec![
                "test",
                "-p",
                "acacia-boot-linkcheck",
                "--features",
                "desktop",
                "--test",
                "desktop_probe",
                "-j4",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-boot-linkcheck",
                CargoTestTarget::IntegrationTest("desktop_probe"),
            )
            .unix_only()],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(900)),
    ]
}

pub(super) fn host_probe_steps() -> Vec<Step> {
    vec![
        nostd_host_reset_step(
            "isolation.nostd-host-desktop-reset",
            "no_std desktop host probe reset",
            NOSTD_HOST_DESKTOP_OUT,
        ),
        Step::command(
            "isolation.nostd-host-desktop-build",
            "no_std desktop host end-to-end build",
            "cargo",
            vec![
                "run",
                "-p",
                "acacia-dev",
                "--",
                "nostd-host-probe",
                "desktop",
                "--out",
                NOSTD_HOST_DESKTOP_OUT,
            ],
        )
        .with_artifact_evidence()
        .producing_workspace_artifact(NOSTD_HOST_DESKTOP_RECEIPT)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_800)),
        nostd_host_receipt_tripwire_step(
            "isolation.nostd-host-desktop-tripwire",
            "no_std desktop host receipt tripwire",
            NOSTD_HOST_DESKTOP_RECEIPT,
        ),
        nostd_host_reset_step(
            "isolation.nostd-host-bare-reset",
            "no_std bare host probe reset",
            NOSTD_HOST_BARE_OUT,
        ),
        Step::command(
            "isolation.nostd-host-bare-build",
            "no_std bare host end-to-end build",
            "cargo",
            vec![
                "run",
                "-p",
                "acacia-dev",
                "--",
                "nostd-host-probe",
                "bare",
                "--out",
                NOSTD_HOST_BARE_OUT,
            ],
        )
        .with_artifact_evidence()
        .producing_workspace_artifact(NOSTD_HOST_BARE_RECEIPT)
        .producing_workspace_artifact(NOSTD_HOST_BARE_STATICLIB)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_800)),
        Step::command(
            "isolation.nostd-host-bare-tripwire",
            "no_std bare host staticlib symbol tripwire",
            "grep",
            vec!["-q", "-a", "acacia_host_init", NOSTD_HOST_BARE_STATICLIB],
        )
        .with_artifact_evidence()
        .requiring_workspace_artifact(NOSTD_HOST_BARE_STATICLIB)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(30)),
    ]
}

fn nostd_host_reset_step(id: &'static str, name: &'static str, out: &'static str) -> Step {
    Step::command(id, name, "rm", vec!["-rf", out])
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(30))
}

fn nostd_host_receipt_tripwire_step(
    id: &'static str,
    name: &'static str,
    receipt: &'static str,
) -> Step {
    Step::command(id, name, "grep", vec!["-q", "^status=ok$", receipt])
        .with_artifact_evidence()
        .requiring_workspace_artifact(receipt)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(30))
}
