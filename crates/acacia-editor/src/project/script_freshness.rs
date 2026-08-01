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
/// redirects MSBuild's bin/obj into `.acacia-cache`, but a project that was ever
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
mod tests {
    use std::time::Duration;

    use super::*;

    fn write_at(path: &Path, contents: &str, modified: SystemTime) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent directory");
        }
        std::fs::write(path, contents).expect("write fixture file");
        std::fs::File::options()
            .write(true)
            .open(path)
            .expect("reopen fixture file")
            .set_modified(modified)
            .expect("stamp fixture modification time");
    }

    fn write_source(project: &Path, relative: &str, modified: SystemTime) {
        write_at(
            &project.join(SCRIPT_SOURCE_DIR).join(relative),
            "",
            modified,
        );
    }

    fn write_build_manifest(project: &Path, modified: SystemTime) {
        write_at(
            &project
                .join(EDITOR_SCRIPT_OUTPUT_DIR)
                .join(BEHAVIOR_MANIFEST_FILE),
            r#"{"schemaVersion":1,"behaviors":[]}"#,
            modified,
        );
    }

    fn epoch(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn a_project_without_script_sources_never_needs_a_rebuild() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        assert_eq!(script_build_state(project), ScriptBuildState::NoSources);

        // An empty scripts tree, and one holding only non-source files, are both
        // still "no managed scripts".
        std::fs::create_dir_all(project.join(SCRIPT_SOURCE_DIR)).expect("create scripts dir");
        write_source(project, "README.md", epoch(10));
        let state = script_build_state(project);
        assert_eq!(state, ScriptBuildState::NoSources);
        assert!(!state.needs_rebuild());

        // A build output without sources is not stale either.
        write_build_manifest(project, epoch(1));
        assert_eq!(script_build_state(project), ScriptBuildState::NoSources);
    }

    #[test]
    fn sources_without_a_completed_build_report_never_built() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        write_source(project, "Player.cs", epoch(10));

        let state = script_build_state(project);
        assert_eq!(state, ScriptBuildState::NeverBuilt);
        assert!(state.needs_rebuild());
    }

    #[test]
    fn a_source_newer_than_the_build_manifest_is_stale() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        write_source(project, "Player.cs", epoch(10));
        write_source(project, "Game.csproj", epoch(20));
        write_build_manifest(project, epoch(30));
        assert_eq!(script_build_state(project), ScriptBuildState::Fresh);

        // A source edited after the build wins, and is the one reported.
        write_source(project, "nested/Enemy.cs", epoch(40));
        assert_eq!(
            script_build_state(project),
            ScriptBuildState::Stale {
                newest_source: project.join(SCRIPT_SOURCE_DIR).join("nested/Enemy.cs"),
            }
        );

        // The project file counts as a source: editing it alone goes stale.
        write_build_manifest(project, epoch(50));
        assert_eq!(script_build_state(project), ScriptBuildState::Fresh);
        write_source(project, "Game.csproj", epoch(60));
        assert_eq!(
            script_build_state(project),
            ScriptBuildState::Stale {
                newest_source: project.join(SCRIPT_SOURCE_DIR).join("Game.csproj"),
            }
        );
    }

    #[test]
    fn build_intermediates_under_the_source_tree_do_not_count_as_sources() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        write_source(project, "Player.cs", epoch(10));
        write_build_manifest(project, epoch(20));
        for intermediate in BUILD_INTERMEDIATE_DIRS {
            write_source(
                project,
                &format!("{intermediate}/Debug/Generated.cs"),
                epoch(30),
            );
        }

        assert_eq!(script_build_state(project), ScriptBuildState::Fresh);
    }

    #[test]
    fn a_build_at_the_same_instant_as_its_sources_is_fresh() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        write_source(project, "Player.cs", epoch(10));
        write_build_manifest(project, epoch(10));

        let state = script_build_state(project);
        assert_eq!(state, ScriptBuildState::Fresh);
        assert!(!state.needs_rebuild());
    }
}
