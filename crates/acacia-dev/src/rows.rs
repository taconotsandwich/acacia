use std::{collections::BTreeMap, path::Path};

use serde::Serialize;

use crate::{
    cargo_inventory::CargoInventory,
    cargo_target::CargoTestTarget,
    verify::{step_placements, StepPlacement},
    workspace_artifacts::resolve_workspace_path,
};

mod breadth;
mod feature_coverage;

#[cfg(test)]
pub(crate) use self::breadth::breadth_packages;
#[cfg(test)]
pub(crate) use self::feature_coverage::feature_row;
pub(crate) use self::{
    breadth::{
        breadth_rows, coverage_partition, Capability, BUILD_IMPORT_WORKER_FIXTURE,
        EXCLUDED_PACKAGES, NAMED_STEP_PACKAGES,
    },
    feature_coverage::feature_coverage_rows,
};

const USAGE: &str = "usage: acacia-dev rows <breadth|feature-coverage>";

/// One generated verifier step. The old engine turns it into a `Step`, and
/// `acacia-dev rows` prints it as the line the step runner expands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Row {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    /// Cargo's arguments; every generated row runs cargo.
    pub(crate) args: Vec<&'static str>,
    pub(crate) timeout: u64,
    pub(crate) host: Option<Host>,
    pub(crate) env: Vec<(&'static str, &'static str)>,
    pub(crate) workspace_env: Vec<(&'static str, &'static str)>,
    pub(crate) executables: Vec<&'static str>,
    pub(crate) after: Vec<&'static str>,
    pub(crate) kind: RowKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Host {
    LinuxX86_64,
    MacOsAarch64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum RowKind {
    Libtest(Libtest),
    /// A `cargo hack` check, which edits manifests and so runs in a disposable
    /// copy of the sources.
    FeatureCheck,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Libtest {
    pub(crate) package_wide: bool,
    pub(crate) suites: Vec<Suite>,
    pub(crate) capability: Capability,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Suite {
    pub(crate) package: &'static str,
    pub(crate) target: CargoTestTarget,
    pub(crate) lib_runner: Option<&'static str>,
}

impl Host {
    const fn name(self) -> &'static str {
        match self {
            Self::LinuxX86_64 => "linux-x86_64",
            Self::MacOsAarch64 => "macos-aarch64",
        }
    }
}

impl Row {
    fn command(&self) -> Vec<&'static str> {
        let mut command = vec!["cargo"];
        if self.kind == RowKind::FeatureCheck {
            command.extend(["run", "-p", "acacia-dev", "--", "feature-check", "cargo"]);
        }
        command.extend(&self.args);
        command
    }
}

// The step runner's catalog line; serde writes the fields in this order.
#[derive(Serialize)]
struct RowLine<'a> {
    id: &'a str,
    name: &'a str,
    command: Vec<&'a str>,
    timeout: u64,
    tiers: &'a [&'static str],
    env: BTreeMap<&'a str, String>,
    unset: Vec<&'a str>,
    host: Vec<&'a str>,
    probe: Vec<&'a str>,
    kind: Option<&'a str>,
    optional: bool,
    after: &'a [&'static str],
}

pub(crate) fn rows(args: Vec<String>) -> Result<(), String> {
    let generate: fn(&Path, &CargoInventory) -> Result<Vec<Row>, String> = match args.as_slice() {
        [family] if family == "breadth" => breadth_rows,
        [family] if family == "feature-coverage" => |_, inventory| feature_coverage_rows(inventory),
        _ => return Err(USAGE.to_owned()),
    };
    let root = crate::workspace_root()?;
    let rows = generate(&root, &CargoInventory::workspace(&root)?)?;
    let placements = step_placements();
    for row in &rows {
        let placement = placements
            .get(row.id)
            .ok_or_else(|| format!("generated step `{}` is in no verifier tier", row.id))?;
        println!("{}", json_line(&root, row, placement)?);
    }
    Ok(())
}

fn json_line(root: &Path, row: &Row, placement: &StepPlacement) -> Result<String, String> {
    let mut env = row
        .env
        .iter()
        .map(|&(key, value)| (key, value.to_owned()))
        .collect::<BTreeMap<_, _>>();
    for &(key, relative_path) in &row.workspace_env {
        let path = resolve_workspace_path(root, relative_path)?;
        let path = path
            .to_str()
            .ok_or_else(|| format!("{key} path is not UTF-8: {}", path.display()))?;
        env.insert(key, path.to_owned());
    }
    let (unset, probe, kind) = match &row.kind {
        // Host tests share the host artifact tree, as `Step::with_evidence`
        // arranges for the old engine.
        RowKind::Libtest(libtest) => (
            vec!["CARGO_BUILD_TARGET"],
            libtest.capability.probe().into_iter().collect(),
            (!breadth::ROWS_WITHOUT_TESTS.contains(&row.id)).then_some("libtest"),
        ),
        RowKind::FeatureCheck => (Vec::new(), Vec::new(), None),
    };
    let line = RowLine {
        id: row.id,
        name: row.name,
        command: row.command(),
        timeout: row.timeout,
        tiers: &placement.tiers,
        env,
        unset,
        host: row.host.map(Host::name).into_iter().collect(),
        probe,
        kind,
        // Only target-device steps are optional, and no generated row needs one.
        optional: false,
        after: &placement.after,
    };
    serde_json::to_string(&line).map_err(|error| format!("serialize step `{}`: {error}", row.id))
}

/// The same rule as `StepId::is_valid`, for text read at runtime that has no
/// static lifetime to become a `StepId` with.
pub(crate) fn valid_step_id(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-_".contains(&byte)
        })
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
}

#[cfg(test)]
#[path = "tests/rows/mod.rs"]
mod tests;
