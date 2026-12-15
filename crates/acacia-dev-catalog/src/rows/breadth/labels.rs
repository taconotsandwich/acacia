//! Where each breadth row runs, by the rule the host-label contract holds
//! named steps to. A row is `any` (or `any-dev-only-host` when its crate drops
//! Windows support), run once on any supporting host, unless its result can
//! differ by host: it probes a device or adapter, drives a host browser, runs
//! after a host-dependent step, or a package it names tests a platform cfg in
//! its own sources. Such a row is `per-host` (or `dev-only-host`), run on each
//! host, and so is one that runs a GPU test no named step runs, which
//! `ownership` finds. A row that needs an Apple platform runs on the Mac.

use std::collections::BTreeMap;

use crate::{cargo_hack::platforms::supports_windows, cargo_selection::command_selection, step_catalog::CatalogStep};

use super::{Capability, Host, Row, RowKind};

/// The breadth packages whose library builds only for Apple targets, so they
/// hold no tests elsewhere.
pub const MAC_ONLY_PACKAGES: &[&str] = &[];

/// Set each row's host and the tier that runs it there, given each package's
/// first platform cfg and the named steps a row can wait for.
pub(super) fn label(rows: &mut [Row], cfgs: &BTreeMap<String, String>, named: &[CatalogStep]) -> Result<(), String> {
    let hosts = named
        .iter()
        .map(|step| (step.id.as_str(), step.host.as_str()))
        .collect::<BTreeMap<_, _>>();
    for row in rows {
        let capability = match &row.kind {
            RowKind::Libtest(libtest) => libtest.capability,
            RowKind::FeatureCheck { .. } => continue,
        };
        let needs_browser = row.needs().contains(&"chrome-for-testing");
        let packages = command_selection(&row.args)
            .map_err(|error| error.to_string())?
            .cargo
            .packages;
        let mut windows = true;
        for package in &packages {
            windows &= supports_windows(package).map_err(|error| error.to_string())?;
        }
        let mut after_host_step = false;
        for id in row.waits {
            let host = hosts
                .get(id)
                .ok_or_else(|| format!("breadth row `{}` waits for unknown step `{id}`", row.id))?;
            after_host_step |= if windows {
                *host != "any"
            } else {
                !matches!(*host, "any" | "any-dev-only-host")
            };
        }
        let host_dependent = capability.probe().is_some()
            || after_host_step
            || needs_browser
            || packages.is_empty()
            || packages.iter().any(|package| cfgs.contains_key(*package));
        row.host = if capability == Capability::MetalToolchain
            || packages.iter().any(|package| MAC_ONLY_PACKAGES.contains(package))
        {
            Host::MacOsAarch64
        } else if !windows {
            if host_dependent {
                Host::DevOnlyHost
            } else {
                Host::AnyDevOnlyHost
            }
        } else if host_dependent {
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
        Host::AnyDevOnlyHost => &["any-dev-only-host"],
        Host::DevOnlyHost => &["dev-only-host"],
        Host::MacOsAarch64 => &["macos"],
        _ => &["host"],
    }
}

#[cfg(test)]
#[path = "../../tests/rows/breadth/labels.rs"]
mod tests;
