use std::{collections::BTreeMap, path::Path};

use serde::Serialize;

use acacia_dev_support::{cargo_target::CargoTestTarget, workspace_artifacts::resolve_workspace_path};

use crate::cargo_inventory::CargoInventory;

mod breadth;
mod error;
mod feature_coverage;

#[cfg(test)]
pub use self::breadth::{BUILD_IMPORT_WORKER_FIXTURE, breadth_packages};
#[cfg(test)]
pub use self::feature_coverage::feature_row;
pub use self::{
    breadth::{
        BreadthPolicyError, Capability, EXCLUDED_PACKAGES, NAMED_STEP_PACKAGES, breadth_rows, coverage_partition,
    },
    feature_coverage::feature_coverage_rows,
};
pub use error::RowsError;

const USAGE: &str = "usage: acacia-dev-catalog <breadth|feature-coverage|build-groups|package-steps|engine-profile>";

/// The lanes of the bins steps run, by the package whose rows build one: a
/// step that runs a bin holds its lane, and so does every step that can
/// replace or remove that bin or a file it runs, since cargo replaces a bin
/// in place. The bin uplift guard checks both ways that a step holds a lane
/// exactly when it needs it.
pub const BIN_LANES: &[(&str, &str)] = &[
    ("acacia-bindgen", "acacia-bindgen-bin"),
    ("acacia-cli", "acacia-cli-bin"),
    ("acacia-bench", "acacia-dev-test-bin"),
    ("acacia-dev-bundle", "acacia-import-worker-bin"),
    ("acacia-dev-inspect", "acacia-dev-test-bin"),
    ("acacia-dev-packages", "acacia-dev-packages-bin"),
    ("acacia-play-child", "acacia-play-child-bin"),
    ("acacia-runtime", "acacia-runtime-bin"),
    ("acacia-validation", "acacia-validation-bin"),
];

/// Rows whose tests build or run a bin that shares a lane, by row rather than
/// every row of their package.
pub const ROW_BIN_LANES: &[(&str, &str)] = &[
    ("breadth.acacia-cli.editor-sessions", "acacia-play-child-bin"),
    ("breadth.acacia-import", "acacia-cli-bin"),
    ("breadth.acacia-import", "acacia-import-worker-bin"),
];

/// One generated verifier step, which `acacia-dev-catalog` prints as the line
/// the step runner expands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    pub id: &'static str,
    pub name: &'static str,
    /// Cargo's arguments; every generated row runs cargo.
    pub args: Vec<&'static str>,
    pub timeout: u64,
    pub host: Host,
    /// The tiers that run it, each a group of its family's rows recipe.
    pub tiers: &'static [&'static str],
    pub env: Vec<(&'static str, &'static str)>,
    pub workspace_env: Vec<(&'static str, &'static str)>,
    /// The steps the step runner finishes first, from the row's fixture kind.
    pub waits: &'static [&'static str],
    pub kind: RowKind,
}

/// Where a row runs: the step runner's host gate it names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Host {
    Any,
    /// Dev hosts only, giving the same result on every dev host.
    AnyDevOnlyHost,
    /// Every host, whose results can differ, so each runs it.
    PerHost,
    DevOnlyHost,
    NoStd,
    LinuxX86_64,
    MacOsAarch64,
    Windows,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RowKind {
    Libtest(Libtest),
    /// A `cargo hack` check, which edits manifests and so runs in a disposable
    /// copy of the sources.
    FeatureCheck {
        lanes: usize,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Libtest {
    pub package_wide: bool,
    pub suites: Vec<Suite>,
    pub capability: Capability,
}

impl Libtest {
    /// Whether the tests can build the bins of `package`: a package-wide run
    /// builds every target, while cargo builds none of a package's bins to
    /// test its lib alone.
    fn builds_bins_of(&self, package: &str) -> bool {
        self.suites
            .iter()
            .any(|suite| suite.package == package && (self.package_wide || suite.target != CargoTestTarget::Lib))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Suite {
    pub package: &'static str,
    pub target: CargoTestTarget,
    pub lib_runner: Option<&'static str>,
}

/// A family of generated rows. The verify recipe with `rows=<family>`
/// metadata expands to them, and its groups are the tiers of its rows.
pub struct Family {
    pub name: &'static str,
    generate: fn(&Path, &CargoInventory) -> Result<Vec<Row>, RowsError>,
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

pub fn family(name: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|family| family.name == name)
}

impl Family {
    pub fn rows(&self, root: &Path, inventory: &CargoInventory) -> Result<Vec<Row>, RowsError> {
        (self.generate)(root, inventory)
    }
}

fn feature_rows(_root: &Path, inventory: &CargoInventory) -> Result<Vec<Row>, RowsError> {
    let jobs = std::env::var_os("ACACIA_CHECK_JOBS");
    feature_coverage_rows(inventory, jobs.as_deref())
}

impl Host {
    /// Whether a step gated on `gate` runs everywhere this host gate holds.
    /// The `android` and `android-ndk` gates depend on a target setup, not
    /// the host alone, so no generated row host admits them.
    pub fn admits(self, gate: &str) -> bool {
        match gate {
            "any" | "per-host" => true,
            "dev-only-host" | "any-dev-only-host" | "web" => matches!(self, Self::LinuxX86_64 | Self::MacOsAarch64),
            "no-std" => matches!(self, Self::LinuxX86_64 | Self::MacOsAarch64 | Self::NoStd),
            "macos" | "macos-aarch64" | "ios" => self == Self::MacOsAarch64,
            "linux" | "linux-x86_64" | "net" | "ui" => self == Self::LinuxX86_64,
            "windows" => self == Self::Windows,
            "linux-aarch64" | "android" | "android-ndk" => false,
            gate => panic!("unknown verifier host `{gate}`"),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::AnyDevOnlyHost => "any-dev-only-host",
            Self::PerHost => "per-host",
            Self::DevOnlyHost => "dev-only-host",
            Self::NoStd => "no-std",
            Self::LinuxX86_64 => "linux-x86_64",
            Self::MacOsAarch64 => "macos-aarch64",
            Self::Windows => "windows",
        }
    }
}

impl Row {
    pub fn needs(&self) -> Vec<&'static str> {
        match &self.kind {
            RowKind::FeatureCheck { .. } => Vec::new(),
            RowKind::Libtest(libtest) => {
                let mut needs = Vec::new();
                if libtest.capability == Capability::DotnetToolchain {
                    needs.push("dotnet");
                }
                if libtest
                    .suites
                    .iter()
                    .any(|suite| matches!(suite.package, "acacia-browser-test-support" | "acacia-video-fixtures"))
                {
                    needs.push("chrome-for-testing");
                }
                if matches!(
                    self.id,
                    "breadth.acacia-build" | "breadth.acacia-bindgen" | "breadth.acacia-audio"
                ) {
                    needs.push("node");
                }
                if matches!(
                    self.id,
                    "breadth.acacia-import" | "breadth.acacia-import.shader-compiler" | "breadth.acacia-editor-host"
                ) {
                    needs.push("dotnet");
                }
                needs
            }
        }
    }

    pub fn command(&self) -> Vec<&'static str> {
        let mut command = vec!["cargo"];
        if matches!(self.kind, RowKind::FeatureCheck { .. }) {
            command.extend([
                "run",
                "-p",
                "acacia-dev-check",
                "--locked",
                "--",
                "feature-check",
                "cargo",
            ]);
        }
        let separator = self
            .args
            .iter()
            .position(|word| *word == "--")
            .unwrap_or(self.args.len());
        command.extend(&self.args[..separator]);
        // Feature checks prune dev-dependencies in their source copy; the
        // lockfile guard permits pruning without changing dependency identities.
        // A test row runs every target it selects, whichever of them fails.
        if matches!(self.kind, RowKind::Libtest(_)) {
            for flag in ["--locked", "--no-fail-fast"] {
                if !self.args[..separator].contains(&flag) {
                    command.push(flag);
                }
            }
        }
        command.extend(&self.args[separator..]);
        command
    }

    pub fn probe(&self) -> Option<&'static str> {
        match &self.kind {
            RowKind::Libtest(libtest) => libtest.capability.probe(),
            RowKind::FeatureCheck { .. } => None,
        }
    }

    /// Steps that share a resource never run at once. Single-lane feature
    /// checks share one source snapshot and cache; with multiple lanes they
    /// claim a free lane at runtime, bounded by run-steps --jobs. A row that
    /// builds the bins of a package in `BIN_LANES` rebuilds the binary another
    /// step's tests run.
    pub fn resources(&self) -> Vec<&'static str> {
        match &self.kind {
            RowKind::Libtest(libtest) => {
                let mut resources = libtest.capability.resources().to_vec();
                resources.extend(
                    BIN_LANES
                        .iter()
                        .filter(|(package, _)| libtest.builds_bins_of(package))
                        .map(|&(_, lane)| lane),
                );
                resources.extend(
                    ROW_BIN_LANES
                        .iter()
                        .filter(|(id, _)| *id == self.id)
                        .map(|&(_, lane)| lane),
                );
                resources
            }
            RowKind::FeatureCheck { lanes: 1 } => vec!["feature-coverage"],
            RowKind::FeatureCheck { .. } => Vec::new(),
        }
    }

    /// The step runner's runner kind; a row without tests has none, so the
    /// zero-test guard does not judge it.
    pub fn runner_kind(&self) -> Option<&'static str> {
        match &self.kind {
            RowKind::Libtest(libtest) => {
                // A separately selected doctest target may contain no examples.
                (!breadth::ROWS_WITHOUT_TESTS.contains(&self.id)
                    && libtest
                        .suites
                        .iter()
                        .any(|suite| !matches!(suite.target, CargoTestTarget::DocTests(_))))
                .then_some("libtest")
            }
            RowKind::FeatureCheck { .. } => None,
        }
    }
}

// The step runner's catalog line; serde writes the fields in this order.
#[derive(Serialize)]
struct RowLine<'a> {
    id: &'a str,
    name: &'a str,
    command: Vec<String>,
    timeout: u64,
    tiers: &'a [&'static str],
    env: BTreeMap<&'a str, String>,
    unset: &'a [&'static str],
    host: Vec<&'a str>,
    probe: Vec<&'a str>,
    needs: Vec<&'a str>,
    resource: Vec<&'static str>,
    kind: Option<&'a str>,
    optional: bool,
    after: &'a [&'static str],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile_reason: Option<String>,
}

pub fn rows(args: Vec<String>) -> Result<(), RowsError> {
    let [name] = args.as_slice() else {
        return Err(RowsError::Usage);
    };
    let family = family(name).ok_or(RowsError::Usage)?;
    let root = acacia_dev_support::workspace_root()?;
    let inventory = CargoInventory::workspace(&root)?;
    let profile = if family.name == "breadth" {
        crate::engine_profile::active_profile()?
    } else {
        None
    };
    for row in family.rows(&root, &inventory)? {
        let context = profile.as_ref().map(|profile| (&inventory, profile));
        println!("{}", json_line_for_profile(&root, &row, context)?);
    }
    Ok(())
}

#[cfg(test)]
fn json_line(root: &Path, row: &Row) -> Result<String, RowsError> {
    json_line_for_profile(root, row, None)
}

fn json_line_for_profile(
    root: &Path,
    row: &Row,
    profile: Option<(&CargoInventory, &acacia_engine_packages::ResolvedEnginePackages)>,
) -> Result<String, RowsError> {
    let mut env = row
        .env
        .iter()
        .map(|&(key, value)| (key, value.to_owned()))
        .collect::<BTreeMap<_, _>>();
    for &(key, relative_path) in &row.workspace_env {
        let path = resolve_workspace_path(root, relative_path)?;
        let path = path.to_str().ok_or_else(|| RowsError::NonUtf8EnvPath {
            key,
            path: path.clone(),
        })?;
        env.insert(key, path.to_owned());
    }
    let mut command = row.command().into_iter().map(str::to_owned).collect::<Vec<_>>();
    let mut profile_reason = None;
    if let Some((inventory, profile)) = profile {
        match crate::engine_profile::rewrite_row_command(row.id, &command, inventory, profile) {
            crate::engine_profile::RewriteOutcome::Unchanged => {}
            crate::engine_profile::RewriteOutcome::Rewritten { command: rewritten, .. } => {
                command = rewritten;
            }
            crate::engine_profile::RewriteOutcome::LeftOut(reason) => {
                profile_reason = Some(reason);
            }
        }
    }
    let line = RowLine {
        id: row.id,
        name: row.name,
        command,
        timeout: row.timeout,
        tiers: row.tiers,
        env,
        unset: &[],
        host: vec![row.host.name()],
        probe: row.probe().into_iter().collect(),
        needs: row.needs(),
        resource: row.resources(),
        kind: row.runner_kind(),
        // Only target-device steps are optional, and no generated row needs one.
        optional: false,
        after: row.waits,
        profile_reason,
    };
    serde_json::to_string(&line).map_err(|source| RowsError::SerializeStep {
        step_id: row.id,
        source,
    })
}

/// Whether `value` is a step id: a lowercase ASCII letter, then lowercase
/// letters, digits, `.`, `-` and `_`.
pub fn valid_step_id(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-_".contains(&byte))
        && value.bytes().next().is_some_and(|byte| byte.is_ascii_lowercase())
}

#[cfg(test)]
#[path = "tests/rows/mod.rs"]
mod tests;
