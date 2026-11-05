use std::{collections::BTreeMap, path::Path};

use serde::Serialize;

use acacia_dev_support::{
    cargo_target::CargoTestTarget, workspace_artifacts::resolve_workspace_path,
};

use crate::cargo_inventory::CargoInventory;

mod breadth;
mod feature_coverage;

#[cfg(test)]
pub(crate) use self::breadth::{breadth_packages, BUILD_IMPORT_WORKER_FIXTURE};
#[cfg(test)]
pub(crate) use self::feature_coverage::feature_row;
pub(crate) use self::{
    breadth::{
        breadth_rows, coverage_partition, Capability, EXCLUDED_PACKAGES, NAMED_STEP_PACKAGES,
    },
    feature_coverage::feature_coverage_rows,
};

const USAGE: &str = "usage: acacia-dev rows <breadth|feature-coverage>";

/// The lanes of the bins steps run, by the package whose rows build one: a
/// step that runs a bin holds its lane, and so does every step that can
/// replace or remove that bin or a file it runs, since cargo replaces a bin
/// in place. The bin uplift guard checks both ways that a step holds a lane
/// exactly when it needs it.
pub(crate) const BIN_LANES: &[(&str, &str)] = &[
    ("acacia-acceptance", "acacia-acceptance-bin"),
    ("acacia-bindgen", "acacia-bindgen-bin"),
    ("acacia-cli", "acacia-cli-bin"),
    ("acacia-dev", "acacia-dev-test-bin"),
    ("acacia-dev-bench", "acacia-dev-test-bin"),
    ("acacia-dev-bundle", "acacia-dev-bundle-bin"),
    ("acacia-dev-docs", "acacia-dev-test-bin"),
    ("acacia-dev-fixtures", "acacia-dev-test-bin"),
    ("acacia-dev-probe", "acacia-dev-test-bin"),
    ("acacia-import", "acacia-cli-bin"),
    ("acacia-ltc-table", "acacia-dev-test-bin"),
    ("acacia-video-fixtures", "acacia-video-fixtures-bin"),
];

/// One generated verifier step, which `acacia-dev rows` prints as the line the
/// step runner expands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Row {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    /// Cargo's arguments; every generated row runs cargo.
    pub(crate) args: Vec<&'static str>,
    pub(crate) timeout: u64,
    pub(crate) host: Option<Host>,
    /// The tiers that run it, each a group of its family's rows recipe.
    pub(crate) tiers: &'static [&'static str],
    pub(crate) env: Vec<(&'static str, &'static str)>,
    pub(crate) workspace_env: Vec<(&'static str, &'static str)>,
    /// The steps the step runner finishes first, from the row's fixture kind.
    pub(crate) waits: &'static [&'static str],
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

/// A family of generated rows. The verify recipe with `rows=<family>`
/// metadata expands to them, and its groups are the tiers of its rows.
pub(crate) struct Family {
    pub(crate) name: &'static str,
    generate: fn(&Path, &CargoInventory) -> Result<Vec<Row>, String>,
}

static FAMILIES: [Family; 2] = [
    Family {
        name: "breadth",
        generate: breadth_rows,
    },
    Family {
        name: "feature-coverage",
        generate: feature_rows,
    },
];

pub(crate) fn family(name: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|family| family.name == name)
}

impl Family {
    pub(crate) fn rows(&self, root: &Path, inventory: &CargoInventory) -> Result<Vec<Row>, String> {
        (self.generate)(root, inventory)
    }
}

fn feature_rows(_root: &Path, inventory: &CargoInventory) -> Result<Vec<Row>, String> {
    feature_coverage_rows(inventory)
}

impl Host {
    pub(crate) fn admits(self, gate: Option<&str>) -> bool {
        match gate {
            None | Some("unix-desktop") => true,
            Some("macos" | "macos-aarch64") => self == Self::MacOsAarch64,
            Some("linux" | "linux-x86_64") => self == Self::LinuxX86_64,
            Some(gate) => panic!("unknown verifier host `{gate}`"),
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::LinuxX86_64 => "linux-x86_64",
            Self::MacOsAarch64 => "macos-aarch64",
        }
    }
}

impl Row {
    pub(crate) fn command(&self) -> Vec<&'static str> {
        let mut command = vec!["cargo"];
        if self.kind == RowKind::FeatureCheck {
            command.extend(["run", "-p", "acacia-dev", "--", "feature-check", "cargo"]);
        }
        command.extend(&self.args);
        command
    }

    /// Host tests share the host artifact tree, as the verify recipes' test
    /// steps do with `env -u CARGO_BUILD_TARGET`.
    pub(crate) fn unset(&self) -> &'static [&'static str] {
        match self.kind {
            RowKind::Libtest(_) => &["CARGO_BUILD_TARGET"],
            RowKind::FeatureCheck => &[],
        }
    }

    pub(crate) fn probe(&self) -> Option<&'static str> {
        match &self.kind {
            RowKind::Libtest(libtest) => libtest.capability.probe(),
            RowKind::FeatureCheck => None,
        }
    }

    /// Steps that share a resource never run at once. Feature checks share
    /// their checkout's one source snapshot, and a row that tests a package
    /// in `BIN_LANES` rebuilds the binary another step's tests run.
    pub(crate) fn resources(&self) -> Vec<&'static str> {
        match &self.kind {
            RowKind::Libtest(libtest) => {
                let mut resources = libtest.capability.resources().to_vec();
                resources.extend(
                    BIN_LANES
                        .iter()
                        .filter(|(package, _)| {
                            libtest.suites.iter().any(|suite| suite.package == *package)
                        })
                        .map(|&(_, lane)| lane),
                );
                resources
            }
            RowKind::FeatureCheck => vec!["feature-coverage"],
        }
    }

    /// An exclusive step runs with no other step beside it.
    pub(crate) fn exclusive(&self) -> bool {
        match &self.kind {
            RowKind::Libtest(libtest) => libtest.capability.exclusive(),
            RowKind::FeatureCheck => false,
        }
    }

    /// The step runner's runner kind; a row without tests has none, so the
    /// zero-test guard does not judge it.
    pub(crate) fn runner_kind(&self) -> Option<&'static str> {
        match self.kind {
            RowKind::Libtest(_) => {
                (!breadth::ROWS_WITHOUT_TESTS.contains(&self.id)).then_some("libtest")
            }
            RowKind::FeatureCheck => None,
        }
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
    unset: &'a [&'static str],
    host: Vec<&'a str>,
    probe: Vec<&'a str>,
    resource: Vec<&'static str>,
    kind: Option<&'a str>,
    optional: bool,
    exclusive: bool,
    after: &'a [&'static str],
}

pub(crate) fn rows(args: Vec<String>) -> Result<(), String> {
    let [name] = args.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let family = family(name).ok_or_else(|| USAGE.to_owned())?;
    let root = acacia_dev_support::workspace_root()?;
    for row in family.rows(&root, &CargoInventory::workspace(&root)?)? {
        println!("{}", json_line(&root, &row)?);
    }
    Ok(())
}

fn json_line(root: &Path, row: &Row) -> Result<String, String> {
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
    let line = RowLine {
        id: row.id,
        name: row.name,
        command: row.command(),
        timeout: row.timeout,
        tiers: row.tiers,
        env,
        unset: row.unset(),
        host: row.host.map(Host::name).into_iter().collect(),
        probe: row.probe().into_iter().collect(),
        resource: row.resources(),
        kind: row.runner_kind(),
        // Only target-device steps are optional, and no generated row needs one.
        optional: false,
        exclusive: row.exclusive(),
        after: row.waits,
    };
    serde_json::to_string(&line).map_err(|error| format!("serialize step `{}`: {error}", row.id))
}

/// Whether `value` is a step id: a lowercase ASCII letter, then lowercase
/// letters, digits, `.`, `-` and `_`.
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
