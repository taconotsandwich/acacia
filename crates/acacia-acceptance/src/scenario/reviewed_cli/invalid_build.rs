use std::{fs, path::Path};

use super::{CliOutput, artifact::PlatformFileArtifact, inventory::capture_tree, run_cli};
use crate::{
    ObservationUnit, ObservationValue, ScenarioScope,
    scenario::process_observation::path_entry_exists,
};

const REVIEWED_PROFILES: &[&str] = &["dev", "release"];
const REVIEWED_TARGETS: &[&str] = &[
    "windows", "linux", "macos", "steamos", "fedora", "ubuntu", "android", "ios", "ios-sim", "web",
    "bare",
];
const REVIEWED_REJECTION: &str = "the exact typed rejection selected by the reviewed example row";
const REVIEWED_HOST_REJECTION: &str =
    "the exact typed host rejection selected by the reviewed example row";
const REVIEWED_PROJECT_INVENTORY: &str =
    "byte-for-byte identical to the captured pre-build inventory";
const REVIEWED_OUTPUT_INVENTORY: &str =
    "byte-for-byte identical to the captured empty output inventory";

#[derive(Debug)]
struct IndependentRejection {
    error_class: &'static str,
    error_message: String,
}

#[derive(Debug)]
struct OutputInventory {
    existed: bool,
    files: Vec<PlatformFileArtifact>,
}

#[derive(Debug)]
pub(super) struct InvalidBuildObservation {
    independent: IndependentRejection,
    output: CliOutput,
    project_unchanged: bool,
    before_output: OutputInventory,
    after_output: OutputInventory,
    published_artifacts: u64,
    published_manifests: u64,
    published_lockfiles: u64,
    partial_staging_trees: u64,
    parse_wrapper_allowed: bool,
}

pub(super) fn execute(
    scope: &mut ScenarioScope,
    target: &str,
    profile: &str,
) -> Result<InvalidBuildObservation, String> {
    let independent = typed_rejection(target, profile)?;
    let (workspace_root, _) = scope
        .workspace_paths()
        .ok_or_else(|| "invalid-build execution requires an installed workspace".to_owned())?;
    let workspace_root = workspace_root.to_owned();
    let args = ["--target", target, "--profile", profile];
    execute_request(scope, independent, &workspace_root, &args, false)
}

pub(super) fn prepare_host_profiles(scope: &ScenarioScope) -> Result<(), String> {
    let (workspace_root, _) = scope.workspace_paths().ok_or_else(|| {
        "host invalid-build preparation requires an installed workspace".to_owned()
    })?;
    let path = workspace_root.join("acacia.toml");
    let manifest = fs::read_to_string(&path)
        .map_err(|error| format!("read reviewed host manifest {}: {error}", path.display()))?;
    let manifest = format!(
        "{manifest}\n[build.host]\n\n[build.host.a]\nkind = \"no-std\"\n\n[build.host.b]\nkind = \"no-std\"\n"
    );
    fs::write(&path, manifest)
        .map_err(|error| format!("write reviewed host manifest {}: {error}", path.display()))?;
    set_project_panic(workspace_root, "dev", "abort")?;
    set_project_panic(workspace_root, "release", "abort")
}

pub(super) fn execute_host(
    scope: &mut ScenarioScope,
    flags: &str,
    manifest_tweak: &str,
) -> Result<InvalidBuildObservation, String> {
    let independent = host_rejection(flags, manifest_tweak)?;
    let (workspace_root, _) = scope
        .workspace_paths()
        .ok_or_else(|| "host invalid-build execution requires an installed workspace".to_owned())?;
    let workspace_root = workspace_root.to_owned();
    apply_host_manifest_tweak(&workspace_root.join("acacia.toml"), manifest_tweak)?;
    let args = flags.split_ascii_whitespace().collect::<Vec<_>>();
    execute_request(scope, independent, &workspace_root, &args, true)
}

fn execute_request(
    scope: &mut ScenarioScope,
    independent: IndependentRejection,
    workspace_root: &Path,
    args: &[&str],
    parse_wrapper_allowed: bool,
) -> Result<InvalidBuildObservation, String> {
    let output_root = workspace_root.join("builds");
    let before_project = capture_tree(workspace_root, workspace_root)?;
    let before_output = capture_output(workspace_root, &output_root)?;

    let mut command = scope.cli_process()?.command()?;
    command
        .arg("build")
        .arg("--project")
        .arg(workspace_root)
        .args(args);
    let output = run_cli(scope, "invalid-build-cli", "invalid-build CLI", command)?;

    let after_project = capture_tree(workspace_root, workspace_root)?;
    let after_output = capture_output(workspace_root, &output_root)?;
    let published_artifacts = after_output
        .files
        .iter()
        .filter(|file| !is_manifest(&file.path) && !is_lockfile(&file.path))
        .count() as u64;
    let published_manifests = after_output
        .files
        .iter()
        .filter(|file| is_manifest(&file.path))
        .count() as u64;
    let published_lockfiles = after_project
        .iter()
        .filter(|file| is_lockfile(&file.path))
        .count()
        .saturating_sub(
            before_project
                .iter()
                .filter(|file| is_lockfile(&file.path))
                .count(),
        ) as u64;
    let partial_staging_trees = u64::from(after_output.existed);

    Ok(InvalidBuildObservation {
        independent,
        output,
        project_unchanged: before_project == after_project,
        before_output,
        after_output,
        published_artifacts,
        published_manifests,
        published_lockfiles,
        partial_staging_trees,
        parse_wrapper_allowed,
    })
}

impl InvalidBuildObservation {
    pub(super) fn rejection_value(
        &self,
        declared_class: &str,
        declared_message: &str,
    ) -> Result<ObservationValue, String> {
        if declared_class != self.independent.error_class {
            return Err(format!(
                "reviewed Outline declares rejection class `{declared_class}` but the independent \
                 parser derived `{}`",
                self.independent.error_class
            ));
        }
        if declared_message != self.independent.error_message {
            return Err(format!(
                "reviewed Outline declares rejection message `{declared_message}` but the \
                 independent parser derived `{}`",
                self.independent.error_message
            ));
        }
        let expected_stderr = format!("error: {declared_message}\n");
        let matches = self.output.exit_code == Some(1)
            && self.output.stdout.valid_utf8
            && self.output.stdout.text.is_empty()
            && self.output.stderr.valid_utf8
            && self.output.stderr.text == expected_stderr;
        Ok(ObservationValue::Text(if matches {
            REVIEWED_REJECTION.to_owned()
        } else {
            format!(
                "exit={:?}; stdout-utf8={}; stdout={:?}; stderr-utf8={}; stderr={:?}; \
                 independently-derived={}:{}",
                self.output.exit_code,
                self.output.stdout.valid_utf8,
                self.output.stdout.text,
                self.output.stderr.valid_utf8,
                self.output.stderr.text,
                self.independent.error_class,
                self.independent.error_message
            )
        }))
    }

    pub(super) fn host_rejection_value(
        &self,
        declared_message: &str,
    ) -> Result<ObservationValue, String> {
        if declared_message != self.independent.error_message {
            return Err(format!(
                "reviewed host Outline declares rejection message `{declared_message}` but the independent parser derived `{}`",
                self.independent.error_message
            ));
        }
        let ordinary = format!("error: {declared_message}\n");
        let wrapped_parse = self.parse_wrapper_allowed
            && self.output.stderr.text
                == format!(
                    "error: failed to parse acacia.toml: {declared_message}\nin `build.host`\n\n"
                );
        let matches = self.output.exit_code == Some(1)
            && self.output.stdout.valid_utf8
            && self.output.stdout.text.is_empty()
            && self.output.stderr.valid_utf8
            && (self.output.stderr.text == ordinary || wrapped_parse);
        Ok(ObservationValue::Text(if matches {
            REVIEWED_HOST_REJECTION.to_owned()
        } else {
            format!(
                "exit={:?}; stdout-utf8={}; stdout={:?}; stderr-utf8={}; stderr={:?}; independently-derived={}",
                self.output.exit_code,
                self.output.stdout.valid_utf8,
                self.output.stdout.text,
                self.output.stderr.valid_utf8,
                self.output.stderr.text,
                self.independent.error_message
            )
        }))
    }

    pub(super) fn inventory_observations(
        &self,
    ) -> Vec<(&'static str, ObservationUnit, ObservationValue)> {
        let output_unchanged = !self.before_output.existed
            && !self.after_output.existed
            && self.before_output.files == self.after_output.files;
        vec![
            (
                "project.inventory",
                ObservationUnit::Unitless,
                ObservationValue::Text(if self.project_unchanged {
                    REVIEWED_PROJECT_INVENTORY.to_owned()
                } else {
                    "project inventory changed across invalid-build rejection".to_owned()
                }),
            ),
            (
                "output.inventory",
                ObservationUnit::Unitless,
                ObservationValue::Text(if output_unchanged {
                    REVIEWED_OUTPUT_INVENTORY.to_owned()
                } else {
                    format!(
                        "output changed: before-existed={}, before={:?}; after-existed={}, \
                         after={:?}",
                        self.before_output.existed,
                        self.before_output.files,
                        self.after_output.existed,
                        self.after_output.files
                    )
                }),
            ),
        ]
    }

    pub(super) fn publication_observations(
        &self,
    ) -> Vec<(&'static str, ObservationUnit, ObservationValue)> {
        vec![
            count("published-artifact.count", self.published_artifacts),
            count("published-manifest.count", self.published_manifests),
            count("published-lockfile.count", self.published_lockfiles),
            count("partial-staging-tree.count", self.partial_staging_trees),
        ]
    }
}

fn capture_output(workspace_root: &Path, output_root: &Path) -> Result<OutputInventory, String> {
    if !path_entry_exists(output_root)? {
        return Ok(OutputInventory {
            existed: false,
            files: Vec::new(),
        });
    }
    Ok(OutputInventory {
        existed: true,
        files: capture_tree(workspace_root, output_root)?,
    })
}

fn typed_rejection(target: &str, profile: &str) -> Result<IndependentRejection, String> {
    if !REVIEWED_PROFILES.contains(&profile) {
        return Ok(IndependentRejection {
            error_class: "unknown-profile",
            error_message: format!(
                "unknown profile '{profile}'. Valid profiles: {}",
                REVIEWED_PROFILES.join(", ")
            ),
        });
    }

    if !REVIEWED_TARGETS.contains(&target) {
        return Ok(IndependentRejection {
            error_class: "unknown-platform",
            error_message: format!(
                "unknown target platform '{target}'. Valid targets: {}",
                REVIEWED_TARGETS.join(", ")
            ),
        });
    }

    Err(format!(
        "invalid build input unexpectedly matched reviewed target `{target}` and profile \
         `{profile}`"
    ))
}

fn host_rejection(flags: &str, manifest_tweak: &str) -> Result<IndependentRejection, String> {
    let message = match (flags, manifest_tweak) {
        ("--target macos --host x --profile release", "none") => {
            "unknown host profile 'x'; declared profiles: a, b (or the builtin 'std')"
        }
        ("--target macos --host std --profile release", "reserved-std") => {
            "host profile name 'std' is reserved"
        }
        ("--target macos --host a --profile release", "std-heap-bytes") => {
            "host profile 'a' is std and does not take heap_bytes; the field sizes the bare no_std arena"
        }
        ("--target bare --profile release", "none") => {
            "target 'bare' requires a [build.host.<name>] profile with target = \"<bare triple>\" (for example \"aarch64-unknown-none\"), selected with --host or [build.host] default"
        }
        ("--target bare --host a --profile release", "profile-a-linux-target") => {
            "[build.host.a].target \"aarch64-unknown-linux-gnu\" is not a bare-metal triple (expected an OS component of \"none\", like \"aarch64-unknown-none\")"
        }
        ("--target macos --host a --profile release", "release-unwind") => {
            "host profile 'a' requires panic = \"abort\" in [profile.release] of the project's Cargo.toml"
        }
        ("--target macos --host a --profile release --server", "none") => {
            "no_std hosts cannot be servers; use --host std for a dedicated server build"
        }
        ("--target windows --host a --profile release", "none") => {
            "host profile 'a' is no-std and supports the macos, linux and bare targets; 'windows' needs a std host"
        }
        _ => {
            return Err(format!(
                "unreviewed host invalid-build row: flags=`{flags}`, manifest_tweak=`{manifest_tweak}`"
            ));
        }
    };
    Ok(IndependentRejection {
        error_class: "host-request",
        error_message: message.to_owned(),
    })
}

fn apply_host_manifest_tweak(path: &Path, manifest_tweak: &str) -> Result<(), String> {
    if manifest_tweak == "release-unwind" {
        return set_project_panic(
            path.parent().ok_or("manifest parent is missing")?,
            "release",
            "unwind",
        );
    }
    if manifest_tweak == "none" {
        return Ok(());
    }
    let manifest = fs::read_to_string(path)
        .map_err(|error| format!("read reviewed host manifest {}: {error}", path.display()))?;
    let manifest = match manifest_tweak {
        "reserved-std" => format!("{manifest}\n[build.host.std]\nkind = \"no-std\"\n"),
        "std-heap-bytes" => manifest.replacen(
            "[build.host.a]\nkind = \"no-std\"",
            "[build.host.a]\nkind = \"std\"\nheap_bytes = 4096",
            1,
        ),
        "profile-a-linux-target" => manifest.replacen(
            "[build.host.a]\nkind = \"no-std\"",
            "[build.host.a]\nkind = \"no-std\"\ntarget = \"aarch64-unknown-linux-gnu\"",
            1,
        ),
        other => return Err(format!("unknown reviewed host manifest tweak `{other}`")),
    };
    fs::write(path, manifest)
        .map_err(|error| format!("write reviewed host manifest {}: {error}", path.display()))
}

fn set_project_panic(project: &Path, profile: &str, strategy: &str) -> Result<(), String> {
    let path = project.join("Cargo.toml");
    let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let mut cargo: toml::Table = toml::from_str(&text).map_err(|error| error.to_string())?;
    let profiles = cargo
        .entry("profile")
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .ok_or("Cargo profiles must be tables")?;
    profiles
        .entry(profile)
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .ok_or("Cargo profile must be a table")?
        .insert("panic".into(), strategy.into());
    fs::write(
        path,
        toml::to_string(&cargo).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn is_manifest(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|name| name.to_ascii_lowercase().contains("manifest"))
}

fn is_lockfile(path: &str) -> bool {
    path.rsplit('/').next().is_some_and(|name| {
        let lower = name.to_ascii_lowercase();
        lower.ends_with(".lock") || lower == "packages.lock"
    })
}

fn count(id: &'static str, value: u64) -> (&'static str, ObservationUnit, ObservationValue) {
    (id, ObservationUnit::Count, ObservationValue::U64(value))
}
