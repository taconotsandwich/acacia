use std::collections::{BTreeMap, HashMap};

use acacia_core::AssetId;
use acacia_editor::state::AssetEntry;
use acacia_import::{ArtifactChangeKind, ImportOutcome};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AssetChangeKind {
    Imported,
    Moved,
    Deleted,
}

impl AssetChangeKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Imported => "imported",
            Self::Moved => "moved",
            Self::Deleted => "deleted",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetChangeEvent {
    pub kind: AssetChangeKind,
    pub asset: AssetId,
    pub path: String,
    pub old_path: Option<String>,
}

impl AssetChangeEvent {
    pub fn imported(asset: AssetId, path: impl Into<String>) -> Self {
        Self {
            kind: AssetChangeKind::Imported,
            asset,
            path: path.into(),
            old_path: None,
        }
    }

    pub fn deleted(asset: AssetId, path: impl Into<String>) -> Self {
        Self {
            kind: AssetChangeKind::Deleted,
            asset,
            path: path.into(),
            old_path: None,
        }
    }

    pub fn moved(asset: AssetId, path: impl Into<String>, old_path: impl Into<String>) -> Self {
        Self {
            kind: AssetChangeKind::Moved,
            asset,
            path: path.into(),
            old_path: Some(old_path.into()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportedAssetChanges {
    pub events: Vec<AssetChangeEvent>,
}

impl ImportedAssetChanges {
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn changed_ids(&self) -> Vec<AssetId> {
        self.ids(|event| event.kind != AssetChangeKind::Deleted)
    }

    pub fn removed_ids(&self) -> Vec<AssetId> {
        self.ids(|event| event.kind == AssetChangeKind::Deleted)
    }

    fn ids(&self, include: impl Fn(&AssetChangeEvent) -> bool) -> Vec<AssetId> {
        let mut ids: Vec<_> = self
            .events
            .iter()
            .filter(|event| include(event))
            .map(|event| event.asset)
            .collect();
        ids.sort_by_key(ToString::to_string);
        ids.dedup();
        ids
    }

    pub fn extend(&mut self, other: Self) {
        let mut events = BTreeMap::new();
        for event in std::mem::take(&mut self.events)
            .into_iter()
            .chain(other.events)
        {
            events.insert((event.asset.to_string(), event.kind), event);
        }
        self.events = events.into_values().collect();
    }
}

struct AssetSnapshot {
    path: String,
    digest: String,
}

pub struct ImportedAssetActionTracker {
    assets: HashMap<AssetId, AssetSnapshot>,
}

impl ImportedAssetActionTracker {
    pub fn new(assets: &[AssetEntry]) -> Self {
        Self {
            assets: asset_snapshot(assets),
        }
    }

    pub fn update(&mut self, assets: &[AssetEntry]) -> ImportedAssetChanges {
        let next = asset_snapshot(assets);
        let mut events = Vec::new();
        for (id, asset) in &next {
            if let Some(previous) = self.assets.get(id) {
                if previous.path != asset.path {
                    events.push(AssetChangeEvent::moved(*id, &asset.path, &previous.path));
                }
                if previous.digest != asset.digest {
                    events.push(AssetChangeEvent::imported(*id, &asset.path));
                }
            } else {
                events.push(AssetChangeEvent::imported(*id, &asset.path));
            }
        }
        for (id, asset) in &self.assets {
            if !next.contains_key(id) {
                events.push(AssetChangeEvent::deleted(*id, &asset.path));
            }
        }
        self.assets = next;
        let mut changes = ImportedAssetChanges::default();
        changes.extend(ImportedAssetChanges { events });
        changes
    }
}

fn asset_snapshot(assets: &[AssetEntry]) -> HashMap<AssetId, AssetSnapshot> {
    assets
        .iter()
        .filter_map(|asset| {
            asset.id.parse().ok().map(|id| {
                (
                    id,
                    AssetSnapshot {
                        path: asset.path.clone(),
                        digest: asset.import_action_sha256.clone(),
                    },
                )
            })
        })
        .collect()
}

#[cfg(test)]
pub(super) fn imported_asset_changes(
    before: &[AssetEntry],
    after: &[AssetEntry],
) -> ImportedAssetChanges {
    ImportedAssetActionTracker::new(before).update(after)
}

pub(super) fn import_outcome_changes(outcomes: &[ImportOutcome]) -> ImportedAssetChanges {
    let mut events = Vec::new();
    for outcome in outcomes {
        for artifact in &outcome.artifacts {
            let path = artifact.subasset.as_ref().map_or_else(
                || outcome.source_path.clone(),
                |subasset| format!("{}#{subasset}", outcome.source_path),
            );
            match artifact.kind {
                ArtifactChangeKind::Added | ArtifactChangeKind::Updated => {
                    events.push(AssetChangeEvent::imported(artifact.asset_id, path))
                }
                ArtifactChangeKind::Removed => {
                    events.push(AssetChangeEvent::deleted(artifact.asset_id, path))
                }
                ArtifactChangeKind::Unchanged => {}
            }
        }
    }
    let mut changes = ImportedAssetChanges::default();
    changes.extend(ImportedAssetChanges { events });
    changes
}
