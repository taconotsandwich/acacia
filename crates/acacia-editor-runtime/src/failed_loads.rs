//! Imported assets a Play session failed to decode, kept for the editor to
//! import again from source.
//!
//! A session serves the import generation the editor published last
//! ([`ServedImports`]). The asset server reports a load whose bytes do not
//! decode as `AssetEvent::Failed` with `AssetError::Deserialize`; an import
//! cache key does not change when the shape of compiled data does, so those
//! bytes can be an older engine's. After each frame the world notes such a
//! failure of a served asset, once per object, with the object it read, as
//! it notes the imported assets hydrated outside the asset server that do
//! not decode. The step that ran the frames hands the notes to the editor in
//! `PlayStepResult::failed_loads`, and an offscreen frame in
//! `RenderedFrame::failed_loads`.

use std::collections::HashSet;
use std::sync::Arc;

use acacia_asset::{FailedLoad, ImportTarget, ProjectImportStore};
use acacia_ecs::World;
use acacia_editor_play::PlayFailedLoad;
use acacia_loader::AssetEvent;
use acacia_loader::development::decode_failures;

/// The import generation a world's asset server serves.
pub(super) struct ServedImports(pub(super) Arc<ProjectImportStore>);

impl acacia_core::Resource for ServedImports {}

/// The failed loads a world has not handed to the editor, and every object
/// it noted.
#[derive(Default)]
pub(super) struct FailedLoads {
    noted: HashSet<String>,
    pending: Vec<PlayFailedLoad>,
}

impl acacia_core::Resource for FailedLoads {}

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

/// Note the served assets whose load failed to decode in the events `world`
/// holds now.
pub(super) fn collect(world: &mut World) {
    let failed = served_decode_failures(world);
    note(world, failed);
}

/// Note each frame's decode failures in `app`'s world, for an app whose
/// frames something other than a Play step runs.
pub(super) fn collect_each_frame(app: &mut acacia_app::App) {
    app.add_exclusive_system(acacia_ecs::Phase::EarlyUpdate, collect);
}

/// Note `failed` in `world`'s failed loads.
pub(super) fn note(world: &mut World, failed: Vec<PlayFailedLoad>) {
    if world.get_resource::<FailedLoads>().is_none() {
        world.insert_resource(FailedLoads::default());
    }
    world.resource_mut::<FailedLoads>().note(failed);
}

/// The failed loads `world` noted and has not handed over.
pub(super) fn take(world: &mut World) -> Vec<PlayFailedLoad> {
    world
        .get_resource_mut::<FailedLoads>()
        .as_deref_mut()
        .map_or_else(Vec::new, FailedLoads::take)
}

/// The failed loads among `world`'s asset events whose bytes did not decode
/// and whose asset the world's served imports hold.
pub(super) fn served_decode_failures(world: &World) -> Vec<PlayFailedLoad> {
    let (Some(events), Some(served)) = (world.read_events::<AssetEvent>(), world.get_resource::<ServedImports>())
    else {
        return Vec::new();
    };
    decode_failures(events.iter(), &served.0, &ImportTarget::editor())
        .into_iter()
        .map(play_failed_load)
        .collect()
}

/// `failed` as the editor receives it from Play.
pub(super) fn play_failed_load(failed: FailedLoad) -> PlayFailedLoad {
    PlayFailedLoad {
        asset_id: failed.asset_id,
        object_sha256: failed.object_sha256.to_string(),
        message: failed.message,
    }
}
