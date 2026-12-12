//! One graph running in a world of its own, so an editor can show what the graph
//! does without a Play session. The world holds the graph's entity and nothing
//! else, so stepping it has no gameplay side effect, and time moves only when the
//! owner steps it.

use std::time::{Duration, Instant};

use acacia_app::{App, MinimalPlugins, Time};
use acacia_core::AssetState;
use acacia_core::playback::PlaybackHistoryEntry;
use acacia_core::{Asset, AssetId};
use acacia_ecs::{Entity, FrameExecution};
use acacia_loader::{AssetError, AssetEvent, AssetServer, Handle};
use uuid::Uuid;

use super::{AnimationInspectionRecorder, AnimatorInspection, install_animation_inspection};
use crate::components::{Animator3D, PoseOutput, SkeletonRef};
use crate::graph::node::AnimationGraph;
use crate::runtime_plugin::AnimationRuntimePlugin;
use crate::skeleton::Skeleton;
use crate::skinning::SkinningData;

const LOAD_DEADLINE: Duration = Duration::from_secs(30);
const LOAD_POLL: Duration = Duration::from_millis(1);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AnimationPreviewError {
    #[error("could not mount the preview's assets: {0}")]
    Mount(String),
    #[error("asset {0} has not been imported")]
    NotImported(AssetId),
    #[error("asset {asset} did not load: {detail}")]
    Failed { asset: AssetId, detail: String },
    /// The asset's bytes do not decode, as when an older engine wrote its
    /// imported output under the same import action.
    #[error("asset {asset} does not decode: {detail}")]
    Undecodable { asset: AssetId, detail: String },
}

/// A running graph and the readings of it. Dropping it ends the run.
pub struct AnimationPreview {
    app: App,
    entity: Entity,
    id: Uuid,
    graph: AssetId,
    revision: u64,
}

impl AnimationPreview {
    /// Start `graph` from the assets `mount` makes available, the way a Play
    /// session would load them.
    pub fn open(
        graph: AssetId,
        mount: impl FnOnce(&mut AssetServer) -> Result<(), String>,
    ) -> Result<Self, AnimationPreviewError> {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(AnimationRuntimePlugin);
        install_animation_inspection(&mut app);

        let server = app.world.resource_mut::<AssetServer>();
        mount(server).map_err(AnimationPreviewError::Mount)?;
        let graph_handle = load::<AnimationGraph>(server, graph)?;
        let compiled = graph_handle.get().ok_or_else(|| unavailable(graph))?;
        let skeleton = load::<Skeleton>(server, compiled.skeleton_id)?;
        let bones = skeleton
            .get()
            .ok_or_else(|| unavailable(compiled.skeleton_id))?
            .bone_names
            .len();

        let entity = app.world.spawn();
        let id = app.world.assign_id(entity);
        app.world.insert(entity, SkeletonRef { skeleton });
        app.world.insert(entity, Animator3D::from_graph_handle(graph_handle));
        app.world.insert(entity, PoseOutput::new(bones as u16));
        app.world.insert(entity, SkinningData { matrices: Vec::new() });
        Ok(Self {
            app,
            entity,
            id,
            graph,
            revision: compiled.revision().map_err(|error| AnimationPreviewError::Failed {
                asset: graph,
                detail: error.to_string(),
            })?,
        })
    }

    pub fn graph(&self) -> AssetId {
        self.graph
    }

    /// The revision of the graph this preview runs. It does not follow later
    /// edits or imports: a preview of an older revision is told from it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn frame(&self) -> u64 {
        self.app.world.resource::<Time>().frame_count()
    }

    /// The events of the preview's own asset server since the last call,
    /// failed loads among them. The preview's world runs no loader plugin,
    /// so nothing else takes them.
    pub fn drain_asset_events(&self) -> Vec<AssetEvent> {
        self.app.world.resource::<AssetServer>().drain_events()
    }

    /// Run one frame, `delta` seconds after the last.
    pub fn step(&mut self, delta: f32) {
        self.app.world.resource::<AssetServer>().process_dependencies();
        self.app
            .world
            .resource_mut::<Time>()
            .advance_seconds_before_schedule(delta);
        self.app
            .schedule
            .run_frame(&mut self.app.world, FrameExecution::UpdateOnly);
    }

    /// The animator, for playing what the preview should show.
    pub fn animator_mut(&mut self) -> &mut Animator3D {
        self.app
            .world
            .get_component_mut::<Animator3D>(self.entity)
            .expect("a preview's entity lives as long as the preview")
    }

    /// The entity the graph runs on.
    pub fn entity(&self) -> Uuid {
        self.id
    }

    /// The reading of the last frame; none before the first step.
    pub fn inspection(&self) -> Option<AnimatorInspection> {
        self.app
            .world
            .resource::<AnimationInspectionRecorder>()
            .animator(self.id)
            .cloned()
    }

    pub fn history(&self) -> Vec<PlaybackHistoryEntry> {
        self.app
            .world
            .resource::<AnimationInspectionRecorder>()
            .history()
            .entries()
    }
}

fn load<T: Asset>(server: &AssetServer, asset: AssetId) -> Result<Handle<T>, AnimationPreviewError> {
    if !server.has_catalog_entry(asset) {
        return Err(AnimationPreviewError::NotImported(asset));
    }
    let handle = server.load::<T>(asset);
    let deadline = Instant::now() + LOAD_DEADLINE;
    loop {
        server.process_dependencies();
        match handle.state() {
            AssetState::Loaded => return Ok(handle),
            AssetState::Failed | AssetState::Missing => {
                return Err(match handle.error() {
                    Some(error) if matches!(*error, AssetError::Deserialize(_)) => AnimationPreviewError::Undecodable {
                        asset,
                        detail: error.to_string(),
                    },
                    error => AnimationPreviewError::Failed {
                        asset,
                        detail: error.map_or_else(|| "it is missing".to_owned(), |error| error.to_string()),
                    },
                });
            }
            AssetState::NotLoaded | AssetState::Loading => {
                if Instant::now() >= deadline {
                    return Err(AnimationPreviewError::Failed {
                        asset,
                        detail: format!("still loading after {}s", LOAD_DEADLINE.as_secs()),
                    });
                }
                std::thread::sleep(LOAD_POLL);
            }
        }
    }
}

fn unavailable(asset: AssetId) -> AnimationPreviewError {
    AnimationPreviewError::Failed {
        asset,
        detail: "it loaded but is not resident".to_owned(),
    }
}
