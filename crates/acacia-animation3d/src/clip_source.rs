use std::sync::Arc;

use acacia_core::{Asset, AssetId};
use acacia_loader::AssetServer;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::clip::AnimationClip3D;
use crate::pose::PoseBuffer;
use crate::retarget::{RetargetError, RetargetMap, RetargetScratch};
use crate::root_motion::RootMotionDelta;
use crate::skeleton::Skeleton;

mod context;
mod held;
mod lod;
mod streaming;
pub use context::{ClipSampleDiagnostic, ClipSamplingContext};
pub use held::ClipSampler;
pub use streaming::ClipStreamCache;

/// A clip reference and its explicit source-to-target conversion, if required.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipSource {
    pub clip_id: AssetId,
    pub retarget_map: Option<AssetId>,
}

impl From<AssetId> for ClipSource {
    fn from(clip_id: AssetId) -> Self {
        Self {
            clip_id,
            retarget_map: None,
        }
    }
}

impl ClipSource {
    pub fn validate(self) -> Result<(), ClipSampleError> {
        if self.clip_id == AssetId::NIL || self.retarget_map == Some(AssetId::NIL) {
            return Err(ClipSampleError::InvalidAssetReference);
        }
        Ok(())
    }

    pub fn retargeted(clip_id: AssetId, retarget_map: AssetId) -> Self {
        Self {
            clip_id,
            retarget_map: Some(retarget_map),
        }
    }

    pub fn dependencies(self) -> impl Iterator<Item = AssetId> {
        std::iter::once(self.clip_id).chain(self.retarget_map)
    }

    pub fn resolve<'a>(
        self,
        server: &'a AssetServer,
        target_id: AssetId,
    ) -> Result<LoadedClipSource<'a>, ClipSampleError> {
        self.validate()?;
        let clip = resolve_asset::<AnimationClip3D>(server, self.clip_id)?;
        let retarget = if let Some(id) = self.retarget_map {
            let map = resolve_asset::<RetargetMap>(server, id)?;
            validate_clip_identity(&clip, target_id, Some(&map))?;
            let source = resolve_asset::<Skeleton>(server, map.source_skeleton())?;
            Some((map, source))
        } else {
            None
        };
        // Asset loaders validate payloads once; runtime resolution only checks
        // the source/target binding, not every curve and segment each sample.
        validate_clip_identity(
            &clip,
            target_id,
            retarget.as_ref().map(|(map, _)| map.as_ref()),
        )?;
        Ok(LoadedClipSource {
            clip,
            retarget,
            server: Some(server),
        })
    }
}

/// Loaded assets used by both graph sampling and motion-database generation.
pub struct LoadedClipSource<'a> {
    pub clip: Arc<AnimationClip3D>,
    server: Option<&'a AssetServer>,
    retarget: Option<(Arc<RetargetMap>, Arc<Skeleton>)>,
}

#[derive(Default)]
pub struct ClipSamplingScratch {
    /// Keep segment revisions fixed within an evaluation. Standalone samplers
    /// call begin_frame/finish_frame here; ClipSamplingContext owns that lifecycle
    /// automatically for graph evaluation.
    pub streams: ClipStreamCache,
    held: held::HeldPoses,
    source_pose: Vec<crate::skeleton::BoneTransform>,
    retarget: RetargetScratch,
    lod_retarget: Option<lod::RetargetLodSampling>,
}

impl LoadedClipSource<'_> {
    /// Bind already loaded assets, including editor drafts, through the same
    /// skeleton-identity checks as an asset-server-resolved clip source.
    pub fn from_assets(
        clip: Arc<AnimationClip3D>,
        target_id: AssetId,
        retarget: Option<(Arc<RetargetMap>, Arc<Skeleton>)>,
    ) -> Result<Self, ClipSampleError> {
        clip.validate_tracks()?;
        validate_clip_identity(
            &clip,
            target_id,
            retarget.as_ref().map(|(map, _)| map.as_ref()),
        )?;
        Ok(Self {
            clip,
            retarget,
            server: None,
        })
    }

    pub fn sample(
        &self,
        target: &Skeleton,
        time: f32,
        output: &mut PoseBuffer,
        scratch: &mut ClipSamplingScratch,
    ) -> Result<(), ClipSampleError> {
        let tracks = self
            .clip
            .resolve_tracks(self.server, time, &mut scratch.streams)?;
        let time = self.clip.wrap_time(time);
        if let Some((map, source)) = &self.retarget {
            let binding = map.bind(source, target)?;
            scratch.source_pose.clone_from(&source.rest_pose);
            let mut source_pose = PoseBuffer {
                transforms: std::mem::take(&mut scratch.source_pose),
            };
            tracks.tracks().sample(time, source, &mut source_pose);
            let result = binding.apply(&source_pose, output, &mut scratch.retarget);
            scratch.source_pose = source_pose.transforms;
            result?;
        } else {
            output.transforms.clone_from(&target.rest_pose);
            tracks.tracks().sample(time, target, output);
        }
        Ok(())
    }

    pub fn root_motion_delta(
        &self,
        previous: f32,
        cursor: f32,
    ) -> Result<RootMotionDelta, ClipSampleError> {
        let delta = self.clip.root_motion_delta(previous, cursor);
        match &self.retarget {
            Some((map, _)) => Ok(map.transfer_root_motion(delta)?),
            None => Ok(delta),
        }
    }
}

fn validate_clip_identity(
    clip: &AnimationClip3D,
    target_id: AssetId,
    map: Option<&RetargetMap>,
) -> Result<(), ClipSampleError> {
    if let Some(map) = map {
        if map.source_skeleton() != clip.skeleton_id {
            return Err(ClipSampleError::SourceMismatch {
                clip: clip.skeleton_id,
                map: map.source_skeleton(),
            });
        }
        if map.target_skeleton() != target_id {
            return Err(ClipSampleError::TargetMismatch {
                target: target_id,
                map: map.target_skeleton(),
            });
        }
    } else if clip.skeleton_id != AssetId::NIL
        && target_id != AssetId::NIL
        && clip.skeleton_id != target_id
    {
        return Err(ClipSampleError::MapRequired {
            source_skeleton: clip.skeleton_id,
            target: target_id,
        });
    }
    Ok(())
}

pub(crate) fn resolve_asset<T: Asset>(
    server: &AssetServer,
    id: AssetId,
) -> Result<Arc<T>, ClipSampleError> {
    if id == AssetId::NIL {
        return Err(ClipSampleError::InvalidAssetReference);
    }
    let handle = server
        .get_handle::<T>(id)
        .or_else(|| server.has_catalog_entry(id).then(|| server.load::<T>(id)))
        .ok_or(ClipSampleError::Missing { asset: id })?;
    if let Some(error) = handle.error() {
        return Err(ClipSampleError::LoadFailed {
            asset: id,
            reason: error.to_string(),
        });
    }
    handle
        .get()
        .ok_or(ClipSampleError::Unavailable { asset: id })
}

#[derive(Debug, Clone, Error)]
pub enum ClipSampleError {
    #[error("a clip or retarget reference is empty")]
    InvalidAssetReference,
    #[error("animation dependency {asset} is not loaded")]
    Unavailable { asset: AssetId },
    #[error(
        "pose segment {segment} of clip {clip} is still loading; its sampler holds the last pose it produced"
    )]
    SegmentPending { clip: AssetId, segment: AssetId },
    #[error("animation dependency {asset} is absent from the loaded assets and catalogs")]
    Missing { asset: AssetId },
    #[error("animation dependency {asset} failed to load: {reason}")]
    LoadFailed { asset: AssetId, reason: String },
    #[error(
        "clip skeleton {source_skeleton} differs from target {target}; assign an explicit retarget map"
    )]
    MapRequired {
        source_skeleton: AssetId,
        target: AssetId,
    },
    #[error("clip skeleton {clip} differs from the retarget map source {map}")]
    SourceMismatch { clip: AssetId, map: AssetId },
    #[error("target skeleton {target} differs from the retarget map target {map}")]
    TargetMismatch { target: AssetId, map: AssetId },
    #[error(
        "motion database {database} was baked for another hierarchy (skeleton {skeleton}) than the animator's skeleton; re-bake the motion database"
    )]
    MotionDatabaseSkeleton {
        database: AssetId,
        skeleton: AssetId,
    },
    #[error(
        "pending motion query for database {database} has {found} features, the database expects {expected}; the query was dropped"
    )]
    MotionQueryLength {
        database: AssetId,
        expected: usize,
        found: usize,
    },
    #[error(
        "foot placement needs a physics world and the entity's global transform to find the ground; the pose was left unplaced"
    )]
    FootPlacementWithoutWorld,
    #[error(transparent)]
    Retarget(#[from] RetargetError),
    #[error(transparent)]
    Stream(#[from] crate::clip::ClipStreamError),
}
