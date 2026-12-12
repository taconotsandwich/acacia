//! Imported assets a Play session failed to decode, kept for the editor to
//! import again from source.
//!
//! A session serves the import generation the editor published last
//! ([`ServedImports`]). The asset server reports a load whose bytes do not
//! decode as `AssetEvent::Failed` with `AssetError::Deserialize`; an import
//! cache key does not change when the shape of compiled data does, so those
//! bytes can be an older engine's. After each frame the session notes such a
//! failure of a served asset, once per object, with the object it read, and
//! the step that ran the frames hands the notes to the editor in
//! `PlayStepResult::failed_loads`.

use std::collections::HashSet;
use std::sync::Arc;

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_editor_play::PlayFailedLoad;
use acacia_loader::{AssetError, AssetEvent};

use super::session::PlaySession;

/// The import generation a world's asset server serves.
pub(super) struct ServedImports(pub(super) Arc<ProjectImportStore>);

impl acacia_core::Resource for ServedImports {}

/// The failed loads a session has not handed to the editor, and every object
/// it noted.
#[derive(Default)]
pub(super) struct FailedLoads {
    noted: HashSet<String>,
    pending: Vec<PlayFailedLoad>,
}

impl FailedLoads {
    /// Keep the loads of `failed` whose object was not noted before.
    pub(super) fn note(&mut self, failed: Vec<PlayFailedLoad>) {
        for load in failed {
            if self.noted.insert(load.object_sha256.clone()) {
                self.pending.push(load);
            }
        }
    }

    pub(super) fn take(&mut self) -> Vec<PlayFailedLoad> {
        std::mem::take(&mut self.pending)
    }
}

/// Note the served assets whose load failed to decode in the events the
/// session's world holds now.
pub(super) fn collect(session: &mut PlaySession) {
    let failed = served_decode_failures(&session.app.world);
    session.failed_loads.note(failed);
}

/// The failed loads among `world`'s asset events whose bytes did not decode
/// and whose asset the world's served imports hold.
pub(super) fn served_decode_failures(world: &acacia_ecs::World) -> Vec<PlayFailedLoad> {
    let (Some(events), Some(served)) = (world.read_events::<AssetEvent>(), world.get_resource::<ServedImports>())
    else {
        return Vec::new();
    };
    let Some(manifest) = served.0.manifest(&ImportTarget::editor()) else {
        return Vec::new();
    };
    events
        .iter()
        .filter_map(|event| match event {
            AssetEvent::Failed { id, error } if matches!(**error, AssetError::Deserialize(_)) => {
                manifest.output(*id).map(|output| PlayFailedLoad {
                    asset_id: *id,
                    object_sha256: output.object_sha256.to_string(),
                    message: error.to_string(),
                })
            }
            _ => None,
        })
        .collect()
}
