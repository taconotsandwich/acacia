use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use acacia_editor::session::EditorSession;
use acacia_project::{manifest::NativePluginSource, native_plugins::TARGET_TRIPLE};

const SCAN_INTERVAL: Duration = Duration::from_millis(100);
const SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, PartialEq, Eq)]
struct SourceStamp {
    modified: Option<SystemTime>,
    length: u64,
    native: bool,
}

pub(crate) struct ScriptRefresh {
    project: PathBuf,
    sources: BTreeMap<PathBuf, SourceStamp>,
    scanned_at: Option<Instant>,
    changed_at: Option<Instant>,
    native_changed: bool,
}

impl ScriptRefresh {
    /// An editor plugin image that is missing or outdated when the project
    /// opens gets built once the save debounce passes, as an edit would.
    pub(crate) fn new(session: &EditorSession) -> Self {
        let project = PathBuf::from(session.project_path());
        let sources = script_sources(&project).unwrap_or_default();
        let outdated = editor_image_outdated(&project, &sources);
        Self {
            sources,
            project,
            scanned_at: None,
            changed_at: outdated.then(Instant::now),
            native_changed: outdated,
        }
    }

    pub(crate) fn observe(&mut self, session: &EditorSession, now: Instant) {
        if self.project != Path::new(session.project_path()) {
            *self = Self::new(session);
        }
        let enabled = session.script_auto_refresh_enabled();
        if !enabled {
            self.changed_at = None;
            self.native_changed = false;
        }
        if self
            .scanned_at
            .is_some_and(|last| now.saturating_duration_since(last) < SCAN_INTERVAL)
        {
            return;
        }
        self.scanned_at = Some(now);
        let Some(sources) = script_sources(&self.project) else {
            return;
        };
        if sources != self.sources && enabled {
            self.native_changed |= native_sources_changed(&self.sources, &sources);
            self.sources = sources;
            self.changed_at = Some(now);
        } else {
            self.sources = sources;
        }
    }

    /// When the sources are next read for changes.
    pub(crate) fn due(&self, now: Instant) -> Instant {
        self.scanned_at.map_or(now, |last| last + SCAN_INTERVAL)
    }

    pub(crate) fn ready(&self, now: Instant) -> bool {
        self.changed_at
            .is_some_and(|last| now.saturating_duration_since(last) >= SAVE_DEBOUNCE)
    }

    pub(crate) fn take_build_inputs(&mut self, session: &EditorSession) -> bool {
        if self.project != Path::new(session.project_path()) {
            *self = Self::new(session);
        }
        let enabled = session.script_auto_refresh_enabled();
        let mut native_changed = enabled && self.native_changed;
        if let Some(sources) = script_sources(Path::new(session.project_path())) {
            native_changed |= enabled && native_sources_changed(&self.sources, &sources);
            self.sources = sources;
        }
        // Any build brings the editor's plugins up to date, whether or not
        // edits are watched.
        native_changed |= editor_image_outdated(&self.project, &self.sources);
        self.changed_at = None;
        self.native_changed = false;
        native_changed
    }

    pub(crate) fn native_build_failed(&mut self) {
        self.native_changed = true;
    }
}

/// Whether the project opts plugins in to the editor and their published image
/// is missing, built for other plugins, or older than a watched native source.
/// It reads the manifest and the image pointer only; Cargo never runs.
fn editor_image_outdated(project: &Path, sources: &BTreeMap<PathBuf, SourceStamp>) -> bool {
    if project.as_os_str().is_empty() {
        return false;
    }
    let Ok(manifest) = acacia_project::manifest::ProjectManifest::load(project) else {
        return false;
    };
    if !manifest.native_plugins.values().any(|plugin| plugin.editor) {
        return false;
    }
    let pointer = acacia_project::native_plugins::editor_native::pointer(project);
    let Ok(built) = pointer.metadata().and_then(|metadata| metadata.modified()) else {
        return true;
    };
    acacia_project::native_plugins::editor_native::EditorNativeImage::load(project).is_err()
        || sources
            .values()
            .any(|stamp| stamp.native && stamp.modified.is_some_and(|modified| modified > built))
}

fn native_sources_changed(previous: &BTreeMap<PathBuf, SourceStamp>, current: &BTreeMap<PathBuf, SourceStamp>) -> bool {
    current
        .iter()
        .chain(previous)
        .any(|(path, stamp)| stamp.native && current.get(path) != previous.get(path))
}

fn script_sources(project: &Path) -> Option<BTreeMap<PathBuf, SourceStamp>> {
    let mut sources = BTreeMap::new();
    if project.as_os_str().is_empty() {
        return Some(sources);
    }
    let manifest = acacia_project::manifest::ProjectManifest::load(project).ok()?;
    let managed = manifest
        .resolve_engine_packages()
        .is_ok_and(|packages| packages.contains("acacia-script-cs"));
    if managed {
        let mut projects = Vec::new();
        walk(&project.join("assets"), &mut |path| {
            if path.extension().is_some_and(|extension| extension == "csproj") {
                projects.push(path.to_path_buf());
            }
        });
        let mut roots = vec![project.join("assets/scripts/csharp")];
        roots.extend(projects.iter().filter_map(|path| path.parent().map(Path::to_path_buf)));
        roots.sort();
        roots.dedup();
        for root in roots {
            walk(&root, &mut |path| {
                if path
                    .extension()
                    .is_some_and(|extension| extension == "cs" || extension == "csproj")
                    && let Ok(metadata) = path.metadata()
                {
                    sources.insert(
                        path.to_path_buf(),
                        SourceStamp {
                            modified: metadata.modified().ok(),
                            length: metadata.len(),
                            native: false,
                        },
                    );
                }
            });
        }
    }
    let rust_scripts = manifest
        .resolve_engine_packages()
        .is_ok_and(|packages| packages.contains("acacia-script-rs"));
    for path in manifest
        .native_plugins
        .values()
        .filter(|plugin| rust_scripts || plugin.editor)
        .filter_map(|plugin| plugin.crate_path())
    {
        let root = project.join(path);
        walk(&root, &mut |path| {
            if is_native_source(path) || is_cargo_manifest(path) {
                note_native_source(&mut sources, path);
            }
        });
        let mut ancestor = root.parent();
        while let Some(directory) = ancestor.filter(|directory| directory.starts_with(project)) {
            for name in ["Cargo.toml", "Cargo.lock"] {
                note_native_source(&mut sources, &directory.join(name));
            }
            ancestor = directory.parent();
        }
    }
    // A built library the editor loads is a source of its image as it stands.
    for plugin in manifest.native_plugins.values().filter(|plugin| plugin.editor) {
        if let NativePluginSource::Library(libraries) = &plugin.source
            && let Some(library) = libraries.get(TARGET_TRIPLE)
        {
            note_native_source(&mut sources, &project.join(library.replace('\\', "/")));
        }
    }
    Some(sources)
}

fn is_native_source(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension == "rs" || acacia_project::native_plugins::NATIVE_SOURCE_EXTENSIONS.contains(&extension)
        })
}

fn is_cargo_manifest(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name == "Cargo.toml" || name == "Cargo.lock")
}

fn note_native_source(sources: &mut BTreeMap<PathBuf, SourceStamp>, path: &Path) {
    if let Ok(metadata) = path.metadata()
        && metadata.is_file()
    {
        sources.insert(
            path.to_path_buf(),
            SourceStamp {
                modified: metadata.modified().ok(),
                length: metadata.len(),
                native: true,
            },
        );
    }
}

fn walk(root: &Path, visit: &mut impl FnMut(&Path)) {
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|name| name.starts_with('.') || matches!(name, "bin" | "obj" | "target" | "caches"))
            {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                visit(&entry.path());
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/import_watcher/script_refresh.rs"]
mod tests;
