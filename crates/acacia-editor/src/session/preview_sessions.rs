//! Previews a domain opens over the session. Each has an owner, and the session
//! tears owners down when what they show goes away: a document closes, an asset
//! is replaced, the project switches, or Play starts or stops. A domain opens a
//! preview with [`EditorSession::open_preview`] and says what each event means
//! for it through [`PreviewHooks`].

use std::any::Any;
use std::collections::BTreeMap;
use std::path::PathBuf;

use acacia_core::AssetId;

use crate::EditorHistoryReplay;
use crate::state::{AssetLifecycleState, EditorPanelSnapshot};

use super::{EditorCommandResult, EditorRefreshHint, EditorSession, project};

const PREVIEW_REFRESH_HINTS: &[EditorRefreshHint] = &[
    EditorRefreshHint::World,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Assets,
    EditorRefreshHint::Console,
];

/// One opened preview. The session issues ids and never reuses one, so a stale
/// id names nothing rather than a later preview.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PreviewOwnerId(u64);

impl PreviewOwnerId {
    /// The number the session issued, for naming this preview in the runtime.
    #[cfg(all(
        feature = "editor-package-acacia-animation2d",
        feature = "editor-package-acacia-animation3d"
    ))]
    pub(crate) fn raw(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for PreviewOwnerId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

/// What a preview shows, which decides the events that reach it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreviewSubject {
    /// The open world document.
    World,
    /// One registered asset, followed through renames and moves.
    Asset(AssetId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewOwner {
    pub id: PreviewOwnerId,
    /// The domain that opened the preview.
    pub domain: &'static str,
    pub subject: PreviewSubject,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreviewEvent {
    /// The document the preview shows closed, or another took its place.
    DocumentClosed,
    /// The asset the preview shows was imported, rewritten, renamed, moved,
    /// deleted, or brought back by undo or redo.
    AssetReplaced,
    /// The project is about to be replaced. Reaches every preview.
    ProjectSwitched,
    /// Play started. Reaches every preview.
    PlayEntered,
    /// Play stopped, cleanly or not. Reaches every preview.
    PlayExited,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreviewDisposition {
    Keep,
    TearDown,
}

/// What to ask before unsaved preview work is lost.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewPrompt {
    pub title: &'static str,
    pub description: &'static str,
}

/// A preview holding work that a destructive command must ask about first.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UnsavedPreview {
    pub owner: PreviewOwnerId,
    pub prompt: PreviewPrompt,
}

/// A domain's side of one preview. The session holds the value for as long as
/// the preview is open, so the domain keeps its preview state here and reaches
/// it through [`EditorSession::preview`].
///
/// While a hook runs, its preview is out of the registry. Nothing the hook
/// triggers can reach that preview again, so a teardown runs once however
/// events overlap, and a hook that wants its preview gone returns
/// [`PreviewDisposition::TearDown`] rather than closing it.
pub trait PreviewHooks: Any + std::fmt::Debug + Send {
    /// What `event` means for this preview. The default ends it. A project
    /// switch does not ask: the project the preview belongs to is going away,
    /// and unsaved work has already refused the switch.
    fn on_event(
        &mut self,
        _event: PreviewEvent,
        _session: &mut EditorSession,
    ) -> PreviewDisposition {
        PreviewDisposition::TearDown
    }

    /// Release what the preview holds outside this value. `cause` is the event
    /// that ended it, or `None` when its domain closed it.
    fn tear_down(&mut self, _cause: Option<PreviewEvent>, _session: &mut EditorSession) {}

    /// What to ask, while the preview holds work that closing it would lose.
    fn unsaved(&self) -> Option<PreviewPrompt> {
        None
    }

    /// Keep the unsaved work, as the answer to [`unsaved`](Self::unsaved).
    fn apply(&mut self, _session: &mut EditorSession) -> EditorCommandResult {
        EditorCommandResult::no_op("This preview has nothing to apply.", "preview", Vec::new())
    }

    /// Add what the preview shows to a panel snapshot.
    fn project(&self, _snapshot: &mut EditorPanelSnapshot) {}

    /// Assets besides its subject that the preview shows. Replacing one reaches
    /// the preview as [`PreviewEvent::AssetReplaced`].
    fn watched_assets(&self) -> Vec<AssetId> {
        Vec::new()
    }
}

#[derive(Debug)]
struct PreviewEntry {
    owner: PreviewOwner,
    /// Where an asset subject's source file was last seen, in the form journal
    /// and replay paths use. It names the asset once a rename has moved it.
    source_file: Option<PathBuf>,
    hooks: Box<dyn PreviewHooks>,
}

#[derive(Debug, Default)]
pub(super) struct PreviewDomain {
    next_id: u64,
    entries: BTreeMap<PreviewOwnerId, PreviewEntry>,
    /// Whether the last event sent said Play was running.
    play_active: bool,
}

/// A previewed asset's registry row, to tell what a registry rewrite replaced.
pub(super) type PreviewAssetRow = (AssetId, Option<(String, String, AssetLifecycleState)>);

impl EditorSession {
    pub fn open_preview(
        &mut self,
        domain: &'static str,
        subject: PreviewSubject,
        hooks: Box<dyn PreviewHooks>,
    ) -> PreviewOwnerId {
        self.previews.next_id += 1;
        let id = PreviewOwnerId(self.previews.next_id);
        let source_file = self.preview_source_file(subject);
        let owner = PreviewOwner {
            id,
            domain,
            subject,
        };
        self.previews.entries.insert(
            id,
            PreviewEntry {
                owner,
                source_file,
                hooks,
            },
        );
        id
    }

    /// End a preview on its domain's behalf.
    pub fn close_preview(&mut self, id: PreviewOwnerId) -> EditorCommandResult {
        let Some(mut entry) = self.previews.entries.remove(&id) else {
            return no_such_preview();
        };
        entry.hooks.tear_down(None, self);
        EditorCommandResult::succeeded("Closed preview.", "preview", PREVIEW_REFRESH_HINTS.to_vec())
    }

    /// Keep a preview's unsaved work. The preview stays open.
    pub fn apply_preview(&mut self, id: PreviewOwnerId) -> EditorCommandResult {
        let Some(mut entry) = self.previews.entries.remove(&id) else {
            return no_such_preview();
        };
        let result = entry.hooks.apply(self);
        self.previews.entries.insert(id, entry);
        result
    }

    /// Every open preview's owner, oldest first.
    pub fn preview_owners(&self) -> Vec<PreviewOwner> {
        let entries = self.previews.entries.values();
        entries.map(|entry| entry.owner).collect()
    }

    /// The oldest open preview whose hooks are a `T`.
    pub fn preview<T: PreviewHooks>(&self) -> Option<(PreviewOwnerId, &T)> {
        self.previews.entries.values().find_map(|entry| {
            let hooks: &dyn Any = &*entry.hooks;
            Some((entry.owner.id, hooks.downcast_ref::<T>()?))
        })
    }

    /// The oldest open preview whose hooks are a `T`, to change.
    pub fn preview_mut<T: PreviewHooks>(&mut self) -> Option<(PreviewOwnerId, &mut T)> {
        self.previews.entries.values_mut().find_map(|entry| {
            let hooks: &mut dyn Any = &mut *entry.hooks;
            Some((entry.owner.id, hooks.downcast_mut::<T>()?))
        })
    }

    /// The oldest open preview holding work that closing it would lose.
    pub fn unsaved_preview(&self) -> Option<UnsavedPreview> {
        self.previews.entries.values().find_map(|entry| {
            let prompt = entry.hooks.unsaved()?;
            Some(UnsavedPreview {
                owner: entry.owner.id,
                prompt,
            })
        })
    }

    /// The one way a command journals an asset operation, so previews of what
    /// it changed hear of it.
    pub(super) fn record_asset_operation(&mut self, operation: project::AssetFilesystemOperation) {
        let (asset_ids, paths) = operation.touched();
        self.workspace.record_asset_operation(operation);
        self.previews_assets_replaced(&asset_ids, &paths);
    }

    /// Journal an operation that can take away more than it names, such as the
    /// other assets of a deleted source. It is still one event to a preview.
    pub(super) fn record_asset_removal(
        &mut self,
        operation: project::AssetFilesystemOperation,
        before: Vec<PreviewAssetRow>,
    ) {
        let (mut asset_ids, paths) = operation.touched();
        self.workspace.record_asset_operation(operation);
        asset_ids.extend(self.changed_rows(before));
        self.previews_assets_replaced(&asset_ids, &paths);
    }

    pub(super) fn previews_document_closed(&mut self, subject: PreviewSubject) {
        self.dispatch_preview_event(PreviewEvent::DocumentClosed, |entry| {
            entry.owner.subject == subject
        });
    }

    /// Tell previews what an import replaced. One source can import to several
    /// assets, and a preview of any of them, or watching any of them, is
    /// replaced along with it.
    pub(super) fn previews_imports_replaced(&mut self, asset_ids: &[AssetId]) {
        let state = &self.workspace.state;
        let source_file =
            |id: &AssetId| project::registered_asset_source_file(state, &id.to_string());
        let paths: Vec<_> = asset_ids.iter().filter_map(source_file).collect();
        let watched = self
            .previews
            .entries
            .values()
            .flat_map(|entry| entry.hooks.watched_assets())
            .filter(|id| source_file(id).is_some_and(|file| paths.contains(&file)));
        let replaced: Vec<_> = asset_ids.iter().copied().chain(watched).collect();
        self.previews_assets_replaced(&replaced, &paths);
    }

    pub(super) fn previews_assets_replaced(&mut self, asset_ids: &[AssetId], paths: &[PathBuf]) {
        self.dispatch_preview_event(PreviewEvent::AssetReplaced, |entry| {
            if entry
                .hooks
                .watched_assets()
                .iter()
                .any(|id| asset_ids.contains(id))
            {
                return true;
            }
            let PreviewSubject::Asset(asset_id) = entry.owner.subject else {
                return false;
            };
            asset_ids.contains(&asset_id)
                || entry
                    .source_file
                    .as_ref()
                    .is_some_and(|source_file| paths.contains(source_file))
        });
    }

    pub(super) fn previews_history_replayed(&mut self, replay: Option<&EditorHistoryReplay>) {
        if let Some(replay) = replay {
            self.previews_assets_replaced(&replay.affected_asset_ids, &replay.affected_paths);
        }
    }

    /// The rows to hand [`previews_rows_changed`](Self::previews_rows_changed)
    /// once a registry rewrite that does not say which assets it changed is
    /// done.
    pub(super) fn previewed_asset_rows(&self) -> Vec<PreviewAssetRow> {
        let entries = self.previews.entries.values();
        entries
            .flat_map(|entry| {
                let subject = match entry.owner.subject {
                    PreviewSubject::Asset(asset_id) => Some(asset_id),
                    PreviewSubject::World => None,
                };
                subject.into_iter().chain(entry.hooks.watched_assets())
            })
            .map(|asset_id| (asset_id, self.asset_row(asset_id)))
            .collect()
    }

    pub(super) fn previews_rows_changed(&mut self, before: Vec<PreviewAssetRow>) {
        let changed = self.changed_rows(before);
        self.previews_assets_replaced(&changed, &[]);
    }

    fn changed_rows(&self, before: Vec<PreviewAssetRow>) -> Vec<AssetId> {
        before
            .into_iter()
            .filter(|(asset_id, row)| self.asset_row(*asset_id) != *row)
            .map(|(asset_id, _)| asset_id)
            .collect()
    }

    pub(super) fn previews_project_switched(&mut self) {
        self.dispatch_preview_event(PreviewEvent::ProjectSwitched, |_| true);
    }

    /// Tell previews when Play has started or stopped. Called after anything
    /// that can move Play across that line, so a refused enter says nothing and
    /// a run that dies inside a step still ends.
    pub(super) fn sync_previews_with_play(&mut self) {
        let active = self.play_session_state().is_active();
        if std::mem::replace(&mut self.previews.play_active, active) == active {
            return;
        }
        let event = if active {
            PreviewEvent::PlayEntered
        } else {
            PreviewEvent::PlayExited
        };
        self.dispatch_preview_event(event, |_| true);
    }

    pub(super) fn project_previews(&self, snapshot: &mut EditorPanelSnapshot) {
        for entry in self.previews.entries.values() {
            entry.hooks.project(snapshot);
        }
    }

    fn dispatch_preview_event(
        &mut self,
        event: PreviewEvent,
        reaches: impl Fn(&PreviewEntry) -> bool,
    ) {
        let entries = self.previews.entries.values();
        let reached: Vec<_> = entries
            .filter(|entry| reaches(entry))
            .map(|entry| entry.owner.id)
            .collect();
        for id in reached {
            // A hook that ran earlier in this loop may have ended this one.
            let Some(mut entry) = self.previews.entries.remove(&id) else {
                continue;
            };
            let disposition = match event {
                PreviewEvent::ProjectSwitched => PreviewDisposition::TearDown,
                _ => entry.hooks.on_event(event, self),
            };
            match disposition {
                PreviewDisposition::TearDown => entry.hooks.tear_down(Some(event), self),
                PreviewDisposition::Keep => {
                    entry.source_file = self.preview_source_file(entry.owner.subject);
                    self.previews.entries.insert(id, entry);
                }
            }
        }
    }

    fn preview_source_file(&self, subject: PreviewSubject) -> Option<PathBuf> {
        let PreviewSubject::Asset(asset_id) = subject else {
            return None;
        };
        project::registered_asset_source_file(&self.workspace.state, &asset_id.to_string())
    }

    fn asset_row(&self, asset_id: AssetId) -> Option<(String, String, AssetLifecycleState)> {
        let asset_id = asset_id.to_string();
        let assets = self.workspace.state.assets();
        let asset = assets.iter().find(|asset| asset.id == asset_id)?;
        Some((
            asset.path.clone(),
            asset.import_action_sha256.clone(),
            asset.lifecycle_state.clone(),
        ))
    }
}

fn no_such_preview() -> EditorCommandResult {
    EditorCommandResult::no_op("That preview is not open.", "preview", Vec::new())
}
