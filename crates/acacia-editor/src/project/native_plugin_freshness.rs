use std::path::{Path, PathBuf};
use std::time::SystemTime;

use acacia_project::manifest::ProjectManifest;
use acacia_project::native_plugins::resolve_native_plugins;

/// Extensions that feed a cargo build of a plugin crate. `.rs` is the source,
/// `.toml` covers `Cargo.toml` (dependencies, `[lib]`, features) and any config
/// the crate carries, both of which invalidate the artifact just as a source edit
/// does.
const PLUGIN_SOURCE_EXTENSIONS: [&str; 2] = ["rs", "toml"];

/// Files that feed the build without an interesting extension. A lockfile change
/// means a different dependency graph was resolved.
const PLUGIN_SOURCE_FILES: [&str; 1] = ["Cargo.lock"];

/// Directory name skipped while scanning a plugin crate: it holds cargo's own
/// build products, including the artifact this scan measures against.
const CARGO_TARGET_DIR: &str = "target";

/// Where a project's native Rust plugins stand against the dev dynamic libraries
/// play mode loads, measured on the filesystem.
///
/// The play backend loads each plugin from `<crate>/target/debug/<lib>`, so that
/// artifact's modification time is the timestamp of the last cargo build that
/// produced what play would run. Anything newer in the crate has not reached it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativePluginBuildState {
    /// The project declares no native plugin crates, so there is nothing to
    /// build. Every project that never adopted Rust scripting lands here, as does
    /// one whose manifest cannot be read or resolved - the real, actionable error
    /// belongs to the build or the play enter, not to a freshness probe.
    NoPlugins,
    /// A declared plugin has no compiled dynamic library at all, so entering play
    /// would fail outright. A freshly cloned project is the common case:
    /// `target/` is not checked in.
    NeverBuilt { plugin: String },
    /// A plugin source is newer than that plugin's compiled library, so entering
    /// play would run the previously compiled code.
    Stale {
        /// The plugin whose library fell behind, for the caller's reason line.
        plugin: String,
        /// The newest source that outran the build.
        newest_source: PathBuf,
    },
    /// Every declared plugin's sources are at or behind its compiled library.
    Fresh,
}

impl NativePluginBuildState {
    /// Whether a cargo build must run before the compiled libraries match the
    /// project's plugin sources.
    pub fn needs_rebuild(&self) -> bool {
        matches!(self, Self::NeverBuilt { .. } | Self::Stale { .. })
    }
}

/// Compare each declared native plugin crate against the dev dynamic library play
/// mode would load from it. Filesystem-only and cheap enough to run on the UI
/// thread at play-enter: it reads the project manifest, then walks the plugin
/// crates.
///
/// The first plugin found unbuilt or stale is the one reported - the prompt asks
/// a single yes/no question, and one named cause is enough to justify it. A
/// manifest that cannot be loaded or a plugin path that cannot be resolved report
/// `NoPlugins` rather than a guess: the enter itself surfaces those with the full
/// error text.
pub fn native_plugin_build_state(project_dir: &Path) -> NativePluginBuildState {
    let Ok(manifest) = ProjectManifest::load(project_dir) else {
        return NativePluginBuildState::NoPlugins;
    };
    if manifest.native_plugins.is_empty() {
        return NativePluginBuildState::NoPlugins;
    }
    let Ok(plugins) = resolve_native_plugins(project_dir, &manifest) else {
        return NativePluginBuildState::NoPlugins;
    };
    if plugins.is_empty() {
        return NativePluginBuildState::NoPlugins;
    }

    for plugin in plugins {
        let artifact =
            acacia_dylib::dylib_output_path(&plugin.crate_dir, &plugin.library_name, "debug");
        let Some(built) = modified_time(&artifact) else {
            return NativePluginBuildState::NeverBuilt {
                plugin: plugin.package_name,
            };
        };
        if let Some((newest_source, source_modified)) = newest_plugin_source(&plugin.crate_dir) {
            if source_modified > built {
                return NativePluginBuildState::Stale {
                    plugin: plugin.package_name,
                    newest_source,
                };
            }
        }
    }
    NativePluginBuildState::Fresh
}

/// The most recently modified build input under `crate_dir`, or `None` when the
/// crate holds none the scan recognizes.
fn newest_plugin_source(crate_dir: &Path) -> Option<(PathBuf, SystemTime)> {
    let mut pending = vec![crate_dir.to_path_buf()];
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
                if entry.file_name() != CARGO_TARGET_DIR {
                    pending.push(path);
                }
                continue;
            }
            if !is_plugin_source(&path) {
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

fn is_plugin_source(path: &Path) -> bool {
    let named_source = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| PLUGIN_SOURCE_FILES.contains(&name));
    named_source
        || path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| PLUGIN_SOURCE_EXTENSIONS.contains(&extension))
}

fn modified_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const PLUGIN_KEY: &str = "sample";
    const PACKAGE_NAME: &str = "sample-plugin";
    const LIBRARY_NAME: &str = "sample_plugin";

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

    fn plugin_dir(project: &Path) -> PathBuf {
        project.join("plugins").join(PLUGIN_KEY)
    }

    /// A project manifest declaring the fixture plugin crate, plus the crate's own
    /// `Cargo.toml` - resolution parses it, so it has to be real TOML naming a
    /// package and a library.
    fn write_plugin_project(project: &Path, manifest_modified: SystemTime) {
        write_at(
            &project.join("acacia.toml"),
            &format!(
                "[project]\nname = \"native-plugin-freshness\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\n{PLUGIN_KEY} = {{ path = \"plugins/{PLUGIN_KEY}\", importers = false }}\n"
            ),
            manifest_modified,
        );
        write_at(
            &plugin_dir(project).join("Cargo.toml"),
            &format!(
                "[package]\nname = \"{PACKAGE_NAME}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\nname = \"{LIBRARY_NAME}\"\ncrate-type = [\"cdylib\"]\n\n[workspace]\n"
            ),
            manifest_modified,
        );
    }

    fn write_plugin_source(project: &Path, relative: &str, modified: SystemTime) {
        write_at(&plugin_dir(project).join(relative), "", modified);
    }

    fn write_plugin_artifact(project: &Path, modified: SystemTime) {
        write_at(
            &acacia_dylib::dylib_output_path(&plugin_dir(project), LIBRARY_NAME, "debug"),
            "",
            modified,
        );
    }

    fn epoch(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn a_project_without_native_plugins_never_needs_a_rebuild() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        // No manifest at all.
        assert_eq!(
            native_plugin_build_state(project),
            NativePluginBuildState::NoPlugins
        );

        // A manifest with an empty `[native_plugins]` table is the ordinary case
        // for a project that never adopted Rust scripting.
        write_at(
            &project.join("acacia.toml"),
            "[project]\nname = \"no-plugins\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
            epoch(10),
        );
        let state = native_plugin_build_state(project);
        assert_eq!(state, NativePluginBuildState::NoPlugins);
        assert!(!state.needs_rebuild());
    }

    #[test]
    fn a_declared_plugin_whose_path_does_not_resolve_reports_no_plugins() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        write_at(
            &project.join("acacia.toml"),
            "[project]\nname = \"missing-plugin\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\nghost = { path = \"plugins/ghost\", importers = false }\n",
            epoch(10),
        );

        assert_eq!(
            native_plugin_build_state(project),
            NativePluginBuildState::NoPlugins
        );
    }

    #[test]
    fn a_plugin_without_a_compiled_library_reports_never_built() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        write_plugin_project(project, epoch(10));
        write_plugin_source(project, "src/lib.rs", epoch(10));

        let state = native_plugin_build_state(project);
        assert_eq!(
            state,
            NativePluginBuildState::NeverBuilt {
                plugin: PACKAGE_NAME.to_string(),
            }
        );
        assert!(state.needs_rebuild());
    }

    #[test]
    fn a_source_newer_than_the_compiled_library_is_stale() {
        let temp = tempfile::tempdir().expect("create project root");
        // The resolver reports canonical paths, and macOS tempdirs sit behind
        // the `/var` -> `/private/var` symlink.
        let project = temp.path().canonicalize().expect("canonicalize root");
        let project = project.as_path();
        write_plugin_project(project, epoch(10));
        write_plugin_source(project, "src/lib.rs", epoch(20));
        write_plugin_artifact(project, epoch(30));
        assert_eq!(
            native_plugin_build_state(project),
            NativePluginBuildState::Fresh
        );

        // A source edited after the build wins, and is the one reported.
        write_plugin_source(project, "src/systems/spin.rs", epoch(40));
        assert_eq!(
            native_plugin_build_state(project),
            NativePluginBuildState::Stale {
                plugin: PACKAGE_NAME.to_string(),
                newest_source: plugin_dir(project).join("src/systems/spin.rs"),
            }
        );

        // The crate manifest counts as a source: editing it alone goes stale.
        write_plugin_artifact(project, epoch(50));
        assert_eq!(
            native_plugin_build_state(project),
            NativePluginBuildState::Fresh
        );
        write_at(
            &plugin_dir(project).join("Cargo.toml"),
            &std::fs::read_to_string(plugin_dir(project).join("Cargo.toml"))
                .expect("read plugin manifest"),
            epoch(60),
        );
        assert_eq!(
            native_plugin_build_state(project),
            NativePluginBuildState::Stale {
                plugin: PACKAGE_NAME.to_string(),
                newest_source: plugin_dir(project).join("Cargo.toml"),
            }
        );

        // So does the lockfile: a different resolved graph is a different build.
        write_plugin_artifact(project, epoch(70));
        assert_eq!(
            native_plugin_build_state(project),
            NativePluginBuildState::Fresh
        );
        write_plugin_source(project, "Cargo.lock", epoch(80));
        assert_eq!(
            native_plugin_build_state(project),
            NativePluginBuildState::Stale {
                plugin: PACKAGE_NAME.to_string(),
                newest_source: plugin_dir(project).join("Cargo.lock"),
            }
        );
    }

    #[test]
    fn cargo_build_products_do_not_count_as_sources() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        write_plugin_project(project, epoch(10));
        write_plugin_source(project, "src/lib.rs", epoch(10));
        write_plugin_artifact(project, epoch(20));
        write_plugin_source(
            project,
            "target/debug/build/probe/out/generated.rs",
            epoch(30),
        );
        write_plugin_source(project, "target/.rustc_info.toml", epoch(30));

        assert_eq!(
            native_plugin_build_state(project),
            NativePluginBuildState::Fresh
        );
    }

    #[test]
    fn a_library_built_at_the_same_instant_as_its_sources_is_fresh() {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        write_plugin_project(project, epoch(10));
        write_plugin_source(project, "src/lib.rs", epoch(10));
        write_plugin_artifact(project, epoch(10));

        let state = native_plugin_build_state(project);
        assert_eq!(state, NativePluginBuildState::Fresh);
        assert!(!state.needs_rebuild());
    }
}
