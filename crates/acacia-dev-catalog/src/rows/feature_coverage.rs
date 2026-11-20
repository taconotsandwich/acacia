use std::ffi::OsStr;

use crate::{
    cargo_hack::matrix::{self, Check, Package, Target},
    cargo_inventory::{CargoInventory, InventoryKind},
};

use super::{Host, Row, RowKind};

pub fn feature_coverage_rows(
    inventory: &CargoInventory,
    jobs: Option<&OsStr>,
) -> Result<Vec<Row>, String> {
    let lanes = acacia_dev_support::positive_env_usize("ACACIA_CHECK_JOBS", jobs, 1)?;
    let mut rows = Vec::new();
    for (name, package) in &inventory.packages {
        let package = Package {
            name,
            features: &package.features,
            library: package
                .targets
                .iter()
                .any(|target| target.kind == InventoryKind::Library),
        };
        rows.extend(
            matrix::package_checks(&package)?
                .into_iter()
                .map(|check| feature_row(name, check, lanes)),
        );
    }
    Ok(rows)
}

pub fn feature_row(package: &str, check: Check, lanes: usize) -> Row {
    let target = check.target.triple();
    let id = leak(format!(
        "feature-coverage.{}.{target}.{}",
        step_fragment(package),
        check.mode
    ));
    let name = leak(format!(
        "{package} {target} {} feature coverage",
        check.mode
    ));
    // Each row runs in the tier of its host: the bare rows check the pinned
    // aarch64-unknown-none target, the no-std platform.
    let (host, tiers): (_, &'static [&'static str]) = match check.target {
        Target::Linux => (Host::LinuxX86_64, &["linux"]),
        Target::Macos => (Host::MacOsAarch64, &["macos"]),
        Target::Bare => (Host::NoStd, &["no-std"]),
        Target::Windows => (Host::Windows, &["windows"]),
    };
    let timeout = timeout(package, check.target);
    Row {
        id,
        name,
        args: check.args.into_iter().map(leak).collect(),
        timeout,
        host,
        tiers,
        env: Vec::new(),
        workspace_env: Vec::new(),
        waits: &[],
        // Concurrent rows claim the first free lane in dev-check; run-steps
        // limits their count through --jobs.
        kind: RowKind::FeatureCheck { lanes },
    }
}

/// Cold Windows GNU builds outlast the default: acacia-audio's row took
/// 1,971 seconds and acacia-script-cs's 1,202, against 151 and 250 warm.
fn timeout(package: &str, target: Target) -> u64 {
    match (package, target) {
        ("acacia-audio" | "acacia-script-cs", Target::Windows) => 2_400,
        _ => 1_200,
    }
}

fn step_fragment(value: &str) -> String {
    let mut fragment = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' {
            fragment.push(char::from(byte));
        } else {
            fragment.push('_');
            fragment.push_str(&format!("{byte:02x}"));
        }
    }
    fragment
}

fn leak(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}
