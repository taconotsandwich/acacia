use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::{Asset, AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::{AssetServer, UntypedHandle};
use serde::{Deserialize, Serialize};

use crate::clip::streaming::ClipSegment;
use crate::clip::{AnimationClip3D, ClipTrackStorage};
use crate::clip_source::AnimationClipSource;
use crate::components::{AnimationStateError, Animator3D};
use crate::graph::node::{AnimationGraph3D, GraphNode, MirrorMapping};
use crate::montage::Montage3D;
use crate::motion_matching::database::MotionDatabase;
use crate::ragdoll::RagdollMapping3D;
use crate::retarget::RetargetMap;
use crate::skeleton::Skeleton3D;

use super::invalid;

/// Checkpoints record the revision of every reachable asset. Simulation reads
/// only resident clip data, so streamed pose segments are required and pinned
/// only where the pose feeds simulation: ragdoll coupling and motion matching.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct SnapshotAssets {
    revisions: BTreeMap<uuid::Uuid, Revision>,
    #[serde(skip)]
    pins: Vec<SnapshotPin>,
}

// UntypedHandle is a registry reference, not a counted owner. A checkpoint
// must hold one logical reference per dependency until its own final drop.
#[derive(Debug)]
struct SnapshotPin(UntypedHandle);

impl SnapshotPin {
    fn new(handle: UntypedHandle) -> Self {
        handle.add_ref();
        Self(handle)
    }
}

impl Clone for SnapshotPin {
    fn clone(&self) -> Self {
        Self::new(self.0.clone())
    }
}

impl Drop for SnapshotPin {
    fn drop(&mut self) {
        self.0.remove_ref();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Kind {
    Clip,
    Segment,
    Montage,
    MotionDatabase,
    Mirror,
    Retarget,
    Skeleton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Revision {
    kind: Kind,
    content: u128,
}

impl SnapshotAssets {
    pub(super) fn capture(
        world: &World,
        entity: Entity,
        animator: &Animator3D,
        graph: &AnimationGraph3D,
    ) -> Result<Self, AnimationStateError> {
        let server = world.get_resource::<AssetServer>();
        let segments = world.get_component::<RagdollMapping3D>(entity).is_some()
            || graph
                .nodes
                .iter()
                .any(|node| matches!(node, GraphNode::MotionMatch { .. }));
        let mut assets = Self::default();
        for node in &graph.nodes {
            match node {
                GraphNode::SampleClip { clip, .. } => assets.clip(server.as_deref(), *clip, segments)?,
                GraphNode::BlendSpace1D { entries, .. } => {
                    for entry in entries {
                        assets.clip(server.as_deref(), entry.clip, segments)?;
                    }
                }
                GraphNode::BlendSpace2D { entries, .. } => {
                    for entry in entries {
                        assets.clip(server.as_deref(), entry.clip, segments)?;
                    }
                }
                GraphNode::MotionMatch { db_id, .. } => {
                    let database = assets.asset::<MotionDatabase>(server.as_deref(), *db_id, Kind::MotionDatabase)?;
                    for clip in &database.clips {
                        assets.clip(server.as_deref(), *clip, segments)?;
                    }
                }
                GraphNode::Mirror { mirror_map_id, .. } => {
                    assets.asset::<MirrorMapping>(server.as_deref(), *mirror_map_id, Kind::Mirror)?;
                }
                _ => {}
            }
        }
        let outgoing = animator.outgoing_montages().iter();
        for instance in animator
            .montage_instances()
            .values()
            .chain(outgoing.map(|outgoing| &outgoing.instance))
        {
            let montage = assets.asset::<Montage3D>(server.as_deref(), instance.montage_id, Kind::Montage)?;
            for section in &montage.sections {
                assets.clip(server.as_deref(), section.clip, segments)?;
            }
        }
        Ok(assets)
    }

    pub(super) fn matches(&self, other: &Self) -> bool {
        self.revisions == other.revisions
    }

    fn clip(
        &mut self,
        server: Option<&AssetServer>,
        source: AnimationClipSource,
        segments: bool,
    ) -> Result<(), AnimationStateError> {
        let clip = self.asset::<AnimationClip3D>(server, source.clip_id, Kind::Clip)?;
        let references = match &clip.tracks {
            ClipTrackStorage::Segmented(index) if segments => index.segments(),
            _ => &[],
        };
        for reference in references {
            let segment = self.asset::<ClipSegment>(server, reference.id, Kind::Segment)?;
            if !segment.matches(reference) {
                return invalid("rollback clip segment does not match its clip");
            }
        }
        if let Some(id) = source.retarget_map {
            let map = self.asset::<RetargetMap>(server, id, Kind::Retarget)?;
            self.asset::<Skeleton3D>(server, map.source_skeleton(), Kind::Skeleton)?;
        }
        Ok(())
    }

    fn asset<T: Asset + Serialize>(
        &mut self,
        server: Option<&AssetServer>,
        id: AssetId,
        kind: Kind,
    ) -> Result<Arc<T>, AnimationStateError> {
        let handle = server.and_then(|server| server.get_handle::<T>(id));
        let (handle, value) = handle
            .and_then(|handle| handle.get().map(|value| (handle, value)))
            .ok_or_else(|| {
                AnimationStateError::Invalid(format!(
                    "rollback dependency {id} ({}) must be loaded before capture or restore",
                    T::TYPE_NAME
                ))
            })?;
        if let Some(previous) = self.revisions.get(&id.value()) {
            if previous.kind != kind {
                return invalid("rollback dependency has conflicting asset types");
            }
        } else {
            self.revisions.insert(
                id.value(),
                Revision {
                    kind,
                    content: crate::state_codec::identity(&*value)?,
                },
            );
            self.pins.push(SnapshotPin::new(UntypedHandle::from_typed(&handle)));
        }
        Ok(value)
    }
}
