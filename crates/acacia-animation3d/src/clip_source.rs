use std::sync::Arc;

use acacia_core::{Asset, AssetId};
use acacia_loader::AssetServer;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::clip::AnimationClip3D;
use crate::motion_matching::database::MotionDatabase;
use crate::pose::PoseBuffer;
use crate::retarget::{RetargetError, RetargetMap, RetargetScratch};
use crate::root_motion::RootMotionDelta;
use crate::skeleton::{Skeleton, SkeletonLod};

mod context;
mod held;
mod lod;
mod prefetch;
mod streaming;
pub use context::{ClipSampleDiagnostic, ClipSamplingContext};
pub use held::ClipSampler;
pub(crate) use prefetch::ClipPrefetch;
pub use prefetch::{ClipStreamingBudget, ClipStreamingStats};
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
    /// Whether each map binds its source to a target skeleton.
    bindings: IdentityCache<BindingKey<Skeleton>, Result<(), RetargetError>>,
    /// Each map projected onto the bones a target LOD retains.
    lod_bindings:
        IdentityCache<BindingKey<SkeletonLod>, Result<lod::RetargetLodBinding, RetargetError>>,
    /// Whether each motion database was baked for a full target skeleton.
    motion_schemas: IdentityCache<(Arc<MotionDatabase>, Arc<Skeleton>), bool>,
}

type BindingKey<T> = (Arc<RetargetMap>, Arc<Skeleton>, Arc<T>);

/// Results computed once per identity of immutable assets. Entries hold the
/// `Arc`s they are keyed on, so a reloaded asset cannot reuse a cached
/// address. The oldest entry is evicted past a few; a graph blending clips of
/// different maps still fits.
struct IdentityCache<K, V> {
    entries: Vec<(K, V)>,
}

impl<K, V> Default for IdentityCache<K, V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<K, V> IdentityCache<K, V> {
    const CAPACITY: usize = 4;

    fn get_or_insert_with(
        &mut self,
        matches: impl Fn(&K) -> bool,
        insert: impl FnOnce() -> (K, V),
    ) -> &V {
        let index = match self.entries.iter().position(|(key, _)| matches(key)) {
            Some(index) => index,
            None => {
                if self.entries.len() == Self::CAPACITY {
                    self.entries.remove(0);
                }
                self.entries.push(insert());
                self.entries.len() - 1
            }
        };
        &self.entries[index].1
    }
}

impl<T, V> IdentityCache<BindingKey<T>, V> {
    fn binding(
        &mut self,
        map: &Arc<RetargetMap>,
        source: &Arc<Skeleton>,
        target: &Arc<T>,
        compute: impl FnOnce() -> V,
    ) -> &V {
        self.get_or_insert_with(
            |(cached_map, cached_source, cached_target)| {
                Arc::ptr_eq(cached_map, map)
                    && Arc::ptr_eq(cached_source, source)
                    && Arc::ptr_eq(cached_target, target)
            },
            || ((map.clone(), source.clone(), target.clone()), compute()),
        )
    }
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

    /// The same assets, reading a streamed clip's segments from `server`.
    pub fn reading_segments_from<'a>(&self, server: &'a AssetServer) -> LoadedClipSource<'a> {
        LoadedClipSource {
            clip: Arc::clone(&self.clip),
            server: Some(server),
            retarget: self.retarget.clone(),
        }
    }

    /// A retargeted source validates its map against both skeletons once per
    /// map, source and target identity in `scratch`, not on every sample.
    pub fn sample(
        &self,
        target: &Arc<Skeleton>,
        time: f32,
        output: &mut PoseBuffer,
        scratch: &mut ClipSamplingScratch,
    ) -> Result<(), ClipSampleError> {
        let tracks = self
            .clip
            .resolve_tracks(self.server, time, &mut scratch.streams)?;
        let time = self.clip.wrap_time(time);
        if let Some((map, source)) = &self.retarget {
            scratch
                .bindings
                .binding(map, source, target, || {
                    map.validate_skeletons(source, target)
                })
                .clone()?;
            let binding = map.bind_validated(source, target);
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

    /// Visit each morph target's weight at `time`, from the tracks a pose at
    /// that time reads.
    pub fn sample_morphs(
        &self,
        time: f32,
        scratch: &mut ClipSamplingScratch,
        mut visit: impl FnMut(&str, f32),
    ) -> Result<(), ClipSampleError> {
        let tracks = self
            .clip
            .resolve_tracks(self.server, time, &mut scratch.streams)?;
        let time = self.clip.wrap_time(time);
        for track in &tracks.tracks().morphs {
            visit(&track.target_name, track.weights.sample(time));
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
