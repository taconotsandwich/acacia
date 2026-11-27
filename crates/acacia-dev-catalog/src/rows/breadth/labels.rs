//! Where each breadth row runs, by the rule the host-label contract holds
//! named steps to. A row is `any`, run once on any host, unless its result can
//! differ by host: it probes a device or adapter, it runs after a step that
//! is not `any`, or a package it names tests a platform cfg in its own
//! sources. Such a row is `per-host`, run on each host, and so is one that
//! runs a GPU test no named step runs, which `ownership` finds. A row that
//! needs an Apple platform runs on the Mac.

use std::collections::BTreeMap;

use crate::{
    cargo_hack::platforms::supports_windows, cargo_selection::command_selection,
    step_catalog::CatalogStep,
};

use super::{Capability, Host, Row, RowKind};

/// The breadth packages whose library builds only for Apple targets, so they
/// hold no tests elsewhere.
pub const MAC_ONLY_PACKAGES: &[&str] = &[];

/// Set each row's host and the tier that runs it there, given each package's
/// first platform cfg and the named steps a row can wait for.
pub(super) fn label(
    rows: &mut [Row],
    cfgs: &BTreeMap<String, String>,
    named: &[CatalogStep],
) -> Result<(), String> {
    let hosts = named
        .iter()
        .map(|step| (step.id.as_str(), step.host.as_str()))
        .collect::<BTreeMap<_, _>>();
    for row in rows {
        let RowKind::Libtest(libtest) = &row.kind else {
            continue;
        };
        let packages = command_selection(&row.args)?.cargo.packages;
        let mut windows = true;
        for package in &packages {
            windows &= supports_windows(package)?;
        }
        let mut after_host_step = false;
        for id in row.waits {
            let host = hosts
                .get(id)
                .ok_or_else(|| format!("breadth row `{}` waits for unknown step `{id}`", row.id))?;
            after_host_step |= *host != "any";
        }
        row.host = if libtest.capability == Capability::MetalToolchain
            || packages
                .iter()
                .any(|package| MAC_ONLY_PACKAGES.contains(package))
        {
            Host::MacOsAarch64
        } else if !windows {
            Host::DevOnlyHost
        } else if libtest.capability.probe().is_some()
            || after_host_step
            || packages.is_empty()
            || packages.iter().any(|package| cfgs.contains_key(*package))
        {
            Host::PerHost
        } else {
            Host::Any
        };
        row.tiers = tiers(row.host);
    }
    Ok(())
}

/// The tier that runs a breadth row on `host`.
pub(super) const fn tiers(host: Host) -> &'static [&'static str] {
    match host {
        Host::Any => &["any"],
        Host::MacOsAarch64 => &["macos"],
        _ => &["host"],
    }
}

#[cfg(test)]
#[path = "../../tests/rows/breadth/labels.rs"]
mod tests;
