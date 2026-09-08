use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::scripts::{BEHAVIOR_MANIFEST_FILE, EDITOR_SCRIPT_OUTPUT_DIR};

/// Project-relative directory holding the C# sources the script build compiles.
/// This is the same tree `run_build_scripts_blocking` resolves its entry csproj
/// from, so it is exactly the input set a rebuild would consume.
const SCRIPT_SOURCE_DIR: &str = "assets/scripts";

/// Extensions that feed the script build. `.cs` is the compiled source; the
/// `.csproj` selects which sources and references the build uses, so editing it
/// invalidates the output just as a source edit does.
const SCRIPT_SOURCE_EXTENSIONS: [&str; 2] = ["cs", "csproj"];

/// Directory names skipped while scanning for sources. `Directory.Build.props`
/// redirects MSBuild's bin/obj into `.acacia/cache`, but a project that was ever
/// compiled by bare `dotnet` tooling can still carry them here, and their
/// generated `.cs` files are build products, not authored sources.
const BUILD_INTERMEDIATE_DIRS: [&str; 2] = ["bin", "obj"];

/// Where the editor's compiled script output stands against the project's C#
/// sources, as measured against the artifacts a script build actually writes.
///
/// The build ends by running `Acacia.Weaver --metadata`, which writes
/// `behavior_manifest.json` into the script output directory; that file's
/// modification time is therefore the timestamp of the last script build that
/// completed successfully. Anything newer under `assets/scripts` has not been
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
        &project_dir.join(SCRIPT_SOURCE_DIR),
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
/// it walks `assets/scripts` and stats one manifest.
///
/// Unreadable entries are skipped rather than guessed at - a source the editor
/// cannot stat cannot be shown to be newer than the build.
pub fn script_build_state(project_dir: &Path) -> ScriptBuildState {
    let Some((newest_source, source_modified)) =
        newest_script_source(&project_dir.join(SCRIPT_SOURCE_DIR))
    else {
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

/// The most recently modified script source under `scripts_dir`, or `None` when
/// the tree holds no sources at all.
fn newest_script_source(scripts_dir: &Path) -> Option<(PathBuf, SystemTime)> {
    let mut pending = vec![scripts_dir.to_path_buf()];
    let mut newest: Option<(PathBuf, SystemTime)> = None;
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
            if !is_script_source(&path) {
                continue;
            }
            let Some(modified) = modified_time(&path) else {
                continue;
            };
            if newest.as_ref().is_none_or(|(_, best)| modified > *best) {
                newest = Some((path, modified));
            }
        }
    }
    newest
}

fn is_script_source(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| SCRIPT_SOURCE_EXTENSIONS.contains(&extension))
}

fn modified_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

#[cfg(test)]
#[path = "../tests/project/script_freshness/mod.rs"]
mod tests;
