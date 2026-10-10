use crate::{
    cargo_hack::matrix::{self, Check, Package, Target},
    cargo_inventory::{CargoInventory, InventoryKind},
};

use super::{Host, Row, RowKind};

pub(crate) fn feature_coverage_rows(inventory: &CargoInventory) -> Result<Vec<Row>, String> {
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
                .map(|check| feature_row(name, check)),
        );
    }
    Ok(rows)
}

pub(crate) fn feature_row(package: &str, check: Check) -> Row {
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
    // No tier runs the Windows rows until there is a Windows dev host.
    let (host, tiers): (_, &'static [&'static str]) = match check.target {
        Target::Linux => (Some(Host::LinuxX86_64), &["linux"]),
        Target::Macos => (Some(Host::MacOsAarch64), &["mac"]),
        Target::Bare => (None, &["linux"]),
        Target::Windows => (None, &[]),
    };
    Row {
        id,
        name,
        args: check.args.into_iter().map(leak).collect(),
        timeout: 1_200,
        host,
        tiers,
        env: vec![("CARGO_BUILD_JOBS", "2")],
        workspace_env: Vec::new(),
        waits: &[],
        kind: RowKind::FeatureCheck,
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
