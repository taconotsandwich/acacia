use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::scripts::{BEHAVIOR_MANIFEST_FILE, EDITOR_SCRIPT_OUTPUT_DIR};

/// Project-relative inputs the script build consumes, each either a tree to walk
/// or a single file.
///
/// `assets` holds the C# `run_build_scripts_blocking` compiles and the
/// `.acaciadata` descriptors the Roslyn generators turn into more C#;
/// `caches/bindings` holds the descriptors the engine writes for those same
/// generators; `settings/project/audio_mixer.toml` is the audio-bus generator's
/// only input. Together they are what `Directory.Build.props` hands the
/// compiler, so nothing outside them can change what a rebuild produces.
const SCRIPT_SOURCE_ROOTS: [&str; 3] = [
    "assets",
    "caches/bindings",
    "settings/project/audio_mixer.toml",
];

/// Extensions that feed the script build. `.cs` is the compiled source; the
/// `.csproj` selects which sources and references the build uses; `.acaciadata`
/// descriptors reach the compiler as `<AdditionalFiles>`. The audio mixer is
/// the only TOML input; Rust Cargo manifests do not feed the managed build.
const SCRIPT_SOURCE_EXTENSIONS: [&str; 3] = ["cs", "csproj", "acaciadata"];

/// Directory names skipped while scanning for sources. `Directory.Build.props`
/// redirects MSBuild's bin/obj into `caches/builds`, but a project that was ever
/// compiled by bare `dotnet` tooling can still carry them here, and their
/// generated `.cs` files are build products, not authored sources.
const BUILD_INTERMEDIATE_DIRS: [&str; 4] = [
    "bin",
    "obj",
    "target",
    acacia_paths::PROJECT_MACHINE_LOCAL_DIR,
];

/// Where the editor's compiled script output stands against the project's C#
/// sources, as measured against the artifacts a script build actually writes.
///
/// The build ends by running `Acacia.Weaver --metadata`, which writes
/// `behavior_manifest.json` into the script output directory; that file's
/// modification time is therefore the timestamp of the last script build that
/// completed successfully. Anything newer under `assets/scripts/csharp` has not been
/// compiled into the output the editor and the play backend load.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScriptBuildState {
    /// The project authors no C# script sources, so there is nothing to build.
    /// Projects that never adopted managed scripting always land here.
    NoSources,
    /// Sources exist but no script build ever completed, so the output the play
    /// backend loads is absent. A freshly cloned project is the common case: the
    /// build directory is not checked in.
    NeverBuilt,
    /// A source is newer than the last completed script build, so entering play
    /// would run the previously compiled code.
    Stale {
        /// The newest source that outran the build, for the caller's reason line.
        newest_source: PathBuf,
    },
    /// Every source is at or behind the last completed script build.
    Fresh,
}

impl ScriptBuildState {
    /// Whether a script build must run before the compiled output matches the
    /// project's sources.
    pub fn needs_rebuild(&self) -> bool {
        matches!(self, Self::NeverBuilt | Self::Stale { .. })
    }
}

/// Resolve the current project's compiled entry assembly using the same
/// project selection and output directory as Build Scripts.
pub fn built_script_assembly(
    project_dir: &Path,
) -> Result<Option<PathBuf>, super::EditorProjectError> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project_dir)?;
    let csproj = match acacia_project::scaffold::resolve_entry_csproj(
        &project_dir.join("assets/scripts/csharp"),
        manifest.scripting.entry_assembly.as_deref(),
    ) {
        Ok(path) => path,
        Err(acacia_project::scaffold::EntryProjectError::NoCsproj(_)) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let assembly = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR).join(format!(
        "{}.dll",
        acacia_project::scaffold::csproj_assembly_name(&csproj)
    ));
    Ok(assembly.is_file().then_some(assembly))
}

/// Compare the project's C# script sources against its last completed script
/// build. Filesystem-only and cheap enough to run on the UI thread at play-enter:
/// it walks [`SCRIPT_SOURCE_ROOTS`] and stats one manifest.
///
/// Unreadable entries are skipped rather than guessed at - a source the editor
/// cannot stat cannot be shown to be newer than the build.
pub fn script_build_state(project_dir: &Path) -> ScriptBuildState {
    let Some((newest_source, source_modified)) = newest_script_source(project_dir) else {
        return ScriptBuildState::NoSources;
    };
    let manifest = project_dir
        .join(EDITOR_SCRIPT_OUTPUT_DIR)
        .join(BEHAVIOR_MANIFEST_FILE);
    let Some(built) = modified_time(&manifest) else {
        return ScriptBuildState::NeverBuilt;
    };
    if source_modified > built {
        ScriptBuildState::Stale { newest_source }
    } else {
        ScriptBuildState::Fresh
    }
}

/// The most recently modified script source under any of [`SCRIPT_SOURCE_ROOTS`],
/// or `None` when the project holds no sources at all.
fn newest_script_source(project_dir: &Path) -> Option<(PathBuf, SystemTime)> {
    let mut newest: Option<(PathBuf, SystemTime)> = None;
    for root in SCRIPT_SOURCE_ROOTS {
        let root = project_dir.join(root);
        // A root may name one file rather than a tree, which `read_dir` cannot
        // enumerate; stat it directly instead.
        if root.is_file() {
            consider_source(&root, &mut newest);
        } else {
            walk_script_sources(&root, &mut newest);
        }
    }
    newest
}

/// Fold every script source under `root` into `newest`.
fn walk_script_sources(root: &Path, newest: &mut Option<(PathBuf, SystemTime)>) {
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                let name = entry.file_name();
                let skip = name
                    .to_str()
                    .is_some_and(|name| BUILD_INTERMEDIATE_DIRS.contains(&name));
                if !skip {
                    pending.push(path);
                }
                continue;
            }
            consider_source(&path, newest);
        }
    }
}

fn consider_source(path: &Path, newest: &mut Option<(PathBuf, SystemTime)>) {
    if !is_script_source(path) {
        return;
    }
    let Some(modified) = modified_time(path) else {
        return;
    };
    if newest.as_ref().is_none_or(|(_, best)| modified > *best) {
        *newest = Some((path.to_path_buf(), modified));
    }
}

fn is_script_source(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| SCRIPT_SOURCE_EXTENSIONS.contains(&extension))
        || path.ends_with(acacia_project::scaffold::PROJECT_AUDIO_MIXER_CONFIG)
}

fn modified_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

#[cfg(test)]
#[path = "../tests/project/script_freshness/mod.rs"]
mod tests;
