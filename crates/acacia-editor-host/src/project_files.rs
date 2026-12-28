//! OS filesystem watch for project files outside the asset import catalog:
//! `<name>.acaprj`, player settings, the lighting bake profile, script and native
//! plugin sources, and the launcher's recent-projects file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::task::Waker;
use std::time::{Duration, Instant};

use acacia_editor::session::EditorSession;
use acacia_fs::watch::{
    EventWatcher, WatchBatch,
    notify::{self, EventKind, RecursiveMode},
};
use acacia_project::ignore::ACACIA_IGNORE_FILE;

use crate::import_watcher::script_refresh::{
    ScriptRefresh, ScriptWatchRoots, has_pruned_relative_component, is_cargo_manifest_file,
    is_native_script_or_manifest, script_watch_roots,
};

const WATCH_QUIET: Duration = Duration::from_millis(100);
const FALLBACK_POLL_INTERVAL: Duration = Duration::from_secs(5);

pub(crate) trait FileWatcher {
    fn watch(&mut self, path: &Path, mode: RecursiveMode) -> notify::Result<()>;
    fn unwatch(&mut self, path: &Path) -> notify::Result<()>;
    fn drain(&self) -> Vec<WatchBatch>;
    fn set_waker(&self, waker: Waker);
}

impl FileWatcher for EventWatcher {
    fn watch(&mut self, path: &Path, mode: RecursiveMode) -> notify::Result<()> {
        Self::watch(self, path, mode)
    }

    fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        Self::unwatch(self, path)
    }

    fn drain(&self) -> Vec<WatchBatch> {
        Self::drain(self)
    }

    fn set_waker(&self, waker: Waker) {
        Self::set_waker(self, waker);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DirtyProjectFiles {
    pub(crate) manifest: bool,
    pub(crate) ignore: bool,
    pub(crate) player_settings: bool,
    pub(crate) lighting_profile: bool,
    pub(crate) recents: bool,
    pub(crate) scripts: bool,
    resync: bool,
}

impl DirtyProjectFiles {
    pub(crate) fn initial() -> Self {
        Self {
            manifest: true,
            ignore: false,
            player_settings: true,
            lighting_profile: true,
            recents: true,
            scripts: false,
            resync: false,
        }
    }

    pub(crate) fn mark_all(&mut self) {
        self.manifest = true;
        self.ignore = true;
        self.player_settings = true;
        self.lighting_profile = true;
        self.recents = true;
        self.scripts = true;
    }

    pub(crate) fn merge(&mut self, other: Self) {
        self.manifest |= other.manifest;
        self.ignore |= other.ignore;
        self.player_settings |= other.player_settings;
        self.lighting_profile |= other.lighting_profile;
        self.recents |= other.recents;
        self.scripts |= other.scripts;
        self.resync |= other.resync;
    }
}

pub(crate) struct ProjectFilesWatcher {
    watcher: Option<Box<dyn FileWatcher>>,
    watched: BTreeMap<PathBuf, RecursiveMode>,
    desired: BTreeMap<PathBuf, RecursiveMode>,
    raw_project: PathBuf,
    project: Option<PathBuf>,
    manifest_file: Option<PathBuf>,
    ignore_file: Option<PathBuf>,
    settings_dir: Option<PathBuf>,
    assets_dir: Option<PathBuf>,
    recents_file: Option<PathBuf>,
    recents_parent_ready: bool,
    settings_ready: bool,
    lighting_rel: Option<String>,
    lighting_file: Option<PathBuf>,
    lighting_parent_ready: bool,
    script_roots: ScriptWatchRoots,
    last_fallback: Option<Instant>,
}

impl ProjectFilesWatcher {
    pub(crate) fn new(session: &EditorSession) -> Self {
        let mut this = Self {
            watcher: EventWatcher::new(WATCH_QUIET)
                .ok()
                .map(|watcher| Box::new(watcher) as Box<dyn FileWatcher>),
            watched: BTreeMap::new(),
            desired: BTreeMap::new(),
            raw_project: PathBuf::new(),
            project: None,
            manifest_file: None,
            ignore_file: None,
            settings_dir: None,
            assets_dir: None,
            recents_file: None,
            recents_parent_ready: false,
            settings_ready: false,
            lighting_rel: None,
            lighting_file: None,
            lighting_parent_ready: false,
            script_roots: ScriptWatchRoots::default(),
            last_fallback: None,
        };
        let _ = this.sync(session);
        this
    }

    #[cfg(test)]
    pub(crate) fn set_watcher(&mut self, watcher: Option<Box<dyn FileWatcher>>, session: &EditorSession) {
        self.watcher = watcher;
        self.watched.clear();
        self.desired.clear();
        self.last_fallback = None;
        let _ = self.sync(session);
    }

    pub(crate) fn set_waker(&mut self, waker: Waker) {
        if let Some(watcher) = self.watcher.as_ref() {
            watcher.set_waker(waker);
        }
    }

    fn is_covered(&self) -> bool {
        self.desired.is_empty() || (self.watcher.is_some() && self.watched == self.desired)
    }

    pub(crate) fn due(&self, now: Instant) -> Option<Instant> {
        if self.is_covered() {
            return None;
        }
        Some(self.last_fallback.map_or(now, |last| last + FALLBACK_POLL_INTERVAL))
    }

    pub(crate) fn drain(
        &mut self,
        session: &EditorSession,
        script_refresh: &ScriptRefresh,
        now: Instant,
    ) -> DirtyProjectFiles {
        let mut dirty = self.sync_if_inputs_changed(session);
        if let Some(watcher) = self.watcher.as_ref() {
            let batches = watcher.drain();
            let mut paths = Vec::new();
            for batch in batches {
                match batch {
                    Ok(events) => {
                        for event in events {
                            if event.event.need_rescan() {
                                dirty.mark_all();
                                dirty.resync = true;
                            }
                            if matches!(event.event.kind, EventKind::Access(_)) {
                                continue;
                            }
                            paths.extend(event.event.paths);
                        }
                    }
                    Err(_) => {
                        dirty.mark_all();
                        dirty.resync = true;
                    }
                }
            }
            for path in &paths {
                self.classify_event_path(path, script_refresh, &mut dirty);
            }
        }
        if dirty.resync || dirty.manifest {
            let attached = self.sync(session);
            dirty.merge(attached);
        }
        if self.is_covered() {
            self.last_fallback = None;
        } else if self
            .last_fallback
            .is_none_or(|last| now.saturating_duration_since(last) >= FALLBACK_POLL_INTERVAL)
        {
            let retry = self.last_fallback.is_some();
            self.last_fallback = Some(now);
            if retry {
                let attached = self.sync(session);
                dirty.merge(attached);
            }
            dirty.mark_all();
            if self.is_covered() {
                self.last_fallback = None;
            }
        }
        dirty
    }

    pub(crate) fn absorb_asset_updates(
        &mut self,
        session: &EditorSession,
        script_refresh: &ScriptRefresh,
        rel_paths: &[String],
        rescan: bool,
    ) -> DirtyProjectFiles {
        let mut dirty = DirtyProjectFiles::default();
        if rescan {
            dirty.scripts = true;
            dirty.lighting_profile = true;
            dirty.resync = true;
        }
        if !self.raw_project.as_os_str().is_empty() {
            for rel in rel_paths {
                self.classify_event_path(&self.raw_project.join(rel), script_refresh, &mut dirty);
            }
        }
        if dirty.resync {
            let attached = self.sync(session);
            dirty.merge(attached);
        }
        dirty
    }

    #[cfg(test)]
    pub(crate) fn classify_for_test(
        &mut self,
        session: &EditorSession,
        script_refresh: &ScriptRefresh,
        paths: &[PathBuf],
    ) -> DirtyProjectFiles {
        let mut dirty = self.sync_if_inputs_changed(session);
        for path in paths {
            self.classify_event_path(path, script_refresh, &mut dirty);
        }
        if dirty.resync || dirty.manifest {
            let attached = self.sync(session);
            dirty.merge(attached);
        }
        dirty
    }

    fn sync_if_inputs_changed(&mut self, session: &EditorSession) -> DirtyProjectFiles {
        let raw_project = PathBuf::from(session.project_path());
        let recents = session.recents_file().map(|file| normalize_watch_path(&file));
        let lighting_rel = session.presentation().lighting_profile.clone();
        if raw_project != self.raw_project || recents != self.recents_file || lighting_rel != self.lighting_rel {
            return self.sync(session);
        }
        DirtyProjectFiles::default()
    }

    fn sync(&mut self, session: &EditorSession) -> DirtyProjectFiles {
        let mut dirty = DirtyProjectFiles::default();
        let raw_project = PathBuf::from(session.project_path());
        let project_changed = raw_project != self.raw_project;
        if project_changed {
            self.raw_project = raw_project.clone();
            self.settings_ready = false;
            self.lighting_parent_ready = false;
            self.script_roots = ScriptWatchRoots::default();
            dirty.mark_all();
        }
        let has_project = !raw_project.as_os_str().is_empty();
        self.project = has_project.then(|| normalize_watch_path(&raw_project));
        self.manifest_file = has_project
            .then(|| acacia_project::manifest::find_project_manifest(&raw_project).ok())
            .flatten()
            .map(|path| normalize_watch_path(&path));
        self.ignore_file = has_project.then(|| normalize_watch_path(&raw_project.join(ACACIA_IGNORE_FILE)));
        self.settings_dir = has_project.then(|| normalize_watch_path(&raw_project.join("settings")));
        self.assets_dir = has_project.then(|| normalize_watch_path(&raw_project.join("assets")));

        let next_recents = session.recents_file().map(|file| normalize_watch_path(&file));
        if next_recents != self.recents_file {
            self.recents_file = next_recents;
            self.recents_parent_ready = false;
            dirty.recents = true;
        }

        let next_lighting = session.presentation().lighting_profile.clone();
        if next_lighting != self.lighting_rel || project_changed {
            self.lighting_rel = next_lighting;
            self.lighting_file = has_project
                .then_some(self.lighting_rel.as_deref())
                .flatten()
                .map(|rel| normalize_watch_path(&raw_project.join(rel)));
            self.lighting_parent_ready = false;
            dirty.lighting_profile = true;
        }

        let mut desired = BTreeMap::new();
        if let Some(recents) = self.recents_file.as_deref()
            && let Some(parent) = recents.parent()
        {
            let ready = parent.is_dir();
            if ready && !self.recents_parent_ready {
                dirty.recents = true;
            }
            self.recents_parent_ready = ready;
            if let Some(dir) = existing_watch_dir(parent) {
                insert_watch(&mut desired, dir, RecursiveMode::NonRecursive);
            }
        }

        if let Some(project) = self.project.clone() {
            if let Some(dir) = existing_watch_dir(&project) {
                insert_watch(&mut desired, dir, RecursiveMode::NonRecursive);
            }
            if let Some(manifest) = self.manifest_file.as_deref()
                && let Some(parent) = manifest.parent()
                && let Some(dir) = existing_watch_dir(parent)
            {
                insert_watch(&mut desired, dir, RecursiveMode::NonRecursive);
            }
            let raw_settings = self.raw_project.join("settings");
            let settings_ready = raw_settings.is_dir();
            if settings_ready {
                if !self.settings_ready {
                    dirty.player_settings = true;
                }
                if let Some(settings_dir) = self.settings_dir.clone() {
                    insert_watch(&mut desired, settings_dir, RecursiveMode::Recursive);
                }
            } else if let Some(settings_dir) = self.settings_dir.as_deref()
                && let Some(parent) = settings_dir.parent()
                && let Some(dir) = existing_watch_dir(parent)
            {
                insert_watch(&mut desired, dir, RecursiveMode::NonRecursive);
            }
            self.settings_ready = settings_ready;

            if let Some(lighting_file) = self.lighting_file.as_deref()
                && let Some(parent) = lighting_file.parent()
            {
                let ready = parent.is_dir();
                if ready && !self.lighting_parent_ready {
                    dirty.lighting_profile = true;
                }
                self.lighting_parent_ready = ready;
                if let Some(dir) = existing_watch_dir(parent) {
                    insert_watch(&mut desired, dir, RecursiveMode::NonRecursive);
                }
            }

            let next_roots = script_watch_roots(&self.raw_project, normalize_watch_path);
            let new_dirs = next_roots
                .non_pruned_dirs
                .difference(&self.script_roots.non_pruned_dirs)
                .next()
                .is_some();
            if new_dirs && !project_changed {
                dirty.scripts = true;
            }
            if next_roots.managed_enabled
                && let Some(assets_dir) = self.assets_dir.as_deref()
                && let Some(dir) = existing_watch_dir(assets_dir)
            {
                insert_watch(&mut desired, dir, RecursiveMode::NonRecursive);
            }
            for dir in &next_roots.non_pruned_dirs {
                insert_watch(&mut desired, dir.clone(), RecursiveMode::NonRecursive);
            }
            for root in next_roots
                .managed_roots
                .iter()
                .chain(&next_roots.native_crate_roots)
                .chain(&next_roots.native_manifest_dirs)
            {
                if let Some(dir) = existing_watch_dir(root) {
                    insert_watch(&mut desired, dir, RecursiveMode::NonRecursive);
                }
            }
            for lib in &next_roots.native_library_files {
                if let Some(parent) = lib.parent()
                    && let Some(dir) = existing_watch_dir(parent)
                {
                    insert_watch(&mut desired, dir, RecursiveMode::NonRecursive);
                }
            }
            self.script_roots = next_roots;
        } else {
            self.script_roots = ScriptWatchRoots::default();
        }

        self.apply_watches(desired);
        dirty
    }

    fn apply_watches(&mut self, desired: BTreeMap<PathBuf, RecursiveMode>) {
        self.desired = desired;
        let Some(watcher) = self.watcher.as_mut() else {
            self.watched.clear();
            return;
        };
        let stale: Vec<PathBuf> = self
            .watched
            .iter()
            .filter(|&(path, mode)| self.desired.get(path) != Some(mode))
            .map(|(path, _)| path.clone())
            .collect();
        for path in stale {
            let _ = watcher.unwatch(&path);
            self.watched.remove(&path);
        }
        let mut attached = BTreeSet::new();
        for (path, mode) in &self.desired {
            if self.watched.get(path) == Some(mode) {
                continue;
            }
            if watcher.watch(path, *mode).is_ok() {
                attached.insert((path.clone(), *mode));
            }
        }
        for (path, mode) in attached {
            self.watched.insert(path, mode);
        }
        if self.watched == self.desired {
            self.last_fallback = None;
        }
    }

    fn classify_event_path(&self, path: &Path, script_refresh: &ScriptRefresh, dirty: &mut DirtyProjectFiles) {
        let norm = normalize_watch_path(path);
        self.classify_normalized(&norm, script_refresh, dirty);
        if let Some(unfollowed) = unfollowed_leaf_path(path)
            && unfollowed != norm
        {
            self.classify_normalized(&unfollowed, script_refresh, dirty);
        }
    }

    fn classify_normalized(&self, norm: &Path, script_refresh: &ScriptRefresh, dirty: &mut DirtyProjectFiles) {
        if let Some(recents) = self.recents_file.as_deref()
            && (norm == recents || recents.starts_with(norm))
        {
            dirty.recents = true;
            if recents != norm {
                dirty.resync = true;
            }
        }
        let Some(project) = self.project.as_deref() else {
            return;
        };
        if project.starts_with(norm) {
            dirty.manifest = true;
            dirty.ignore = true;
            dirty.player_settings = true;
            dirty.lighting_profile = true;
            dirty.scripts = true;
            dirty.resync = true;
            return;
        }
        if self.ignore_file.as_deref() == Some(norm)
            || (norm.starts_with(project)
                && norm.file_name().and_then(|name| name.to_str()) == Some(ACACIA_IGNORE_FILE))
        {
            dirty.ignore = true;
            return;
        }
        if is_ignored_temp_file(norm) {
            return;
        }
        if let Some(manifest) = self.manifest_file.as_deref()
            && (norm == manifest || manifest.starts_with(norm))
        {
            dirty.manifest = true;
            dirty.scripts = true;
            dirty.resync = true;
        }
        if let Some(settings) = self.settings_dir.as_deref()
            && (norm.starts_with(settings) || settings.starts_with(norm))
        {
            dirty.player_settings = true;
            dirty.resync |= norm.is_dir() || !self.settings_ready || settings.starts_with(norm);
        }
        if let Some(lighting) = self.lighting_file.as_deref()
            && (norm == lighting || lighting.starts_with(norm))
        {
            dirty.lighting_profile = true;
            if norm != lighting {
                dirty.resync = true;
            }
        }
        self.classify_script_roots(project, norm, script_refresh, dirty);
        if let Ok(rel) = norm.strip_prefix(project) {
            if rel.components().count() == 1 && acacia_project::manifest::is_project_manifest_path(norm) {
                dirty.manifest = true;
                dirty.scripts = true;
                dirty.resync = true;
            } else if rel.starts_with("settings") {
                dirty.player_settings = true;
                dirty.resync |= norm.is_dir() || !self.settings_ready;
            } else if !has_pruned_relative_component(rel) && norm.is_dir() {
                dirty.resync = true;
            }
        }
    }

    fn classify_script_roots(
        &self,
        project: &Path,
        norm: &Path,
        script_refresh: &ScriptRefresh,
        dirty: &mut DirtyProjectFiles,
    ) {
        if self
            .script_roots
            .native_library_files
            .iter()
            .any(|lib| norm == lib || lib.starts_with(norm))
        {
            dirty.scripts = true;
            dirty.resync = true;
        }
        if self.script_roots.managed_enabled {
            let under_managed = self.script_roots.managed_roots.iter().any(|root| {
                norm.strip_prefix(root)
                    .is_ok_and(|rel| !has_pruned_relative_component(rel))
            });
            if under_managed {
                if norm.is_dir() || norm.extension().is_some_and(|ext| ext == "csproj") {
                    dirty.resync = true;
                }
                if norm.extension().is_some_and(|ext| ext == "cs" || ext == "csproj") {
                    dirty.scripts = true;
                }
            }
            if self
                .script_roots
                .managed_roots
                .iter()
                .any(|root| root.starts_with(norm))
            {
                dirty.scripts = true;
                dirty.resync = true;
            }
            if let Some(assets) = self.assets_dir.as_deref() {
                if let Ok(rel) = norm.strip_prefix(assets)
                    && !has_pruned_relative_component(rel)
                {
                    if norm.is_dir() {
                        dirty.resync = true;
                    }
                    if norm.extension().is_some_and(|ext| ext == "csproj") {
                        dirty.scripts = true;
                        dirty.resync = true;
                    }
                } else if assets.starts_with(norm) {
                    dirty.resync = true;
                }
            }
        }
        let under_native = self.script_roots.native_crate_roots.iter().any(|root| {
            norm.strip_prefix(root)
                .is_ok_and(|rel| !has_pruned_relative_component(rel))
        });
        if under_native {
            if norm.is_dir() {
                dirty.resync = true;
            }
            if is_native_script_or_manifest(norm) {
                dirty.scripts = true;
            }
        }
        if self
            .script_roots
            .native_crate_roots
            .iter()
            .any(|root| root.starts_with(norm))
        {
            dirty.scripts = true;
            dirty.resync = true;
        }
        if is_cargo_manifest_file(norm)
            && norm
                .parent()
                .is_some_and(|parent| self.script_roots.native_manifest_dirs.iter().any(|dir| dir == parent))
        {
            dirty.scripts = true;
        }
        if !norm.exists() && script_refresh.has_tracked_under(norm, &self.raw_project, project) {
            dirty.scripts = true;
            dirty.resync = true;
        }
    }
}

fn insert_watch(desired: &mut BTreeMap<PathBuf, RecursiveMode>, dir: PathBuf, mode: RecursiveMode) {
    let entry = desired.entry(dir).or_insert(mode);
    if mode == RecursiveMode::Recursive {
        *entry = RecursiveMode::Recursive;
    }
}

fn existing_watch_dir(target: &Path) -> Option<PathBuf> {
    target
        .ancestors()
        .find(|ancestor| !ancestor.as_os_str().is_empty() && ancestor.is_dir())
        .map(normalize_watch_path)
}

fn unfollowed_leaf_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let parent = path.parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    Some(normalize_watch_path(parent).join(name))
}

pub(crate) fn normalize_watch_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    for ancestor in path.ancestors().skip(1) {
        if ancestor.as_os_str().is_empty() {
            break;
        }
        if let Ok(canonical) = ancestor.canonicalize()
            && let Ok(rest) = path.strip_prefix(ancestor)
        {
            return canonical.join(rest);
        }
    }
    path.to_path_buf()
}

fn is_ignored_temp_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if name.starts_with('.') || name.ends_with('~') {
        return true;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext, "tmp" | "swp" | "swx" | "bak"))
}
