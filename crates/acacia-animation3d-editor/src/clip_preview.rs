//! One imported 3D clip, sampled through the runtime's own clip path for
//! inspection. A preview owns no entity: it reports what a pose would do and
//! drives nothing, so scrubbing cannot fire a tag or move a body.

use std::fmt;
use std::sync::Arc;

use acacia_animation_core::{AnimationTag, LoopMode, TagPayload};
use acacia_animation3d::clip::streaming::{ClipSegment, ClipSegmentLoader};
use acacia_animation3d::clip::{AdditiveMode, AdditiveReference, AnimationClip3DLoader};
use acacia_animation3d::clip_source::{AnimationClipSource, ClipSamplingScratch};
use acacia_animation3d::ragdoll::decompose;
use acacia_animation3d::skeleton::Skeleton3DLoader;
use acacia_animation3d::skinning::compute_skinning_matrices_into;
use acacia_animation3d::{AnimationClip3D, BoneTransform, ClipTrackStorage, ClipTracks, PoseBuffer, Skeleton3D};
use acacia_core::{Asset, AssetId};
use acacia_loader::{AssetError, AssetServer, Handle};
use glam::{Mat4, Vec3};

use acacia_editor::state::SkeletonPoseView;

/// Samples drawn along the root-motion path in the viewport.
const ROOT_MOTION_TRAIL: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct ClipPreviewSnapshot {
    pub asset_id: String,
    pub playing: bool,
    /// Rises with every new frame, so a viewport redraws only for a new pose.
    pub revision: u64,
    pub facts: ClipPreviewFacts,
    pub frame: ClipPreviewFrame,
    /// Bindings the last reload had to change or drop.
    pub notices: Vec<String>,
}

/// What stays true of the clip until it is read again.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPreviewFacts {
    pub duration: f32,
    pub sample_rate: f32,
    pub loop_label: &'static str,
    pub storage: String,
    pub skeleton_id: Option<AssetId>,
    pub skeleton: Result<SkeletonPoseView, String>,
    pub bone_tracks: usize,
    pub morph_tracks: usize,
    pub tags: Vec<ClipTagFact>,
    pub markers: Vec<(String, f32)>,
    pub root_motion_trail: Vec<[f32; 3]>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub diagnostics: Vec<String>,
}

impl ClipPreviewFacts {
    pub fn unreadable(error: &str) -> Self {
        Self {
            duration: 0.0,
            sample_rate: 0.0,
            loop_label: "",
            storage: String::new(),
            skeleton_id: None,
            skeleton: Err(error.to_string()),
            bone_tracks: 0,
            morph_tracks: 0,
            tags: Vec::new(),
            markers: Vec::new(),
            root_motion_trail: Vec::new(),
            bounds_min: [0.0; 3],
            bounds_max: [0.0; 3],
            diagnostics: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipTagFact {
    pub name: String,
    pub start_time: f32,
    pub end_time: f32,
    pub payload_keys: Vec<String>,
}

/// What the clip does at one time.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPreviewFrame {
    pub time: f32,
    pub pose: Result<ClipPosePreview, String>,
    pub morphs: Vec<(String, f32)>,
    pub root_motion: Option<ClipRootMotionPreview>,
}

impl ClipPreviewFrame {
    pub fn unreadable(error: &str) -> Self {
        Self {
            time: 0.0,
            pose: Err(error.to_string()),
            morphs: Vec::new(),
            root_motion: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipPosePreview {
    pub parents: Vec<Option<usize>>,
    pub bones: Vec<ClipBoneOutput>,
}

/// One bone's sampled pose, in each form a consumer of the pose reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipBoneOutput {
    pub local: BoneTransform,
    /// Model space: what a socket on this bone follows.
    pub model: [f32; 16],
    /// The matrix this bone contributes to the skinning palette.
    pub skinning: [f32; 16],
    /// The rigid frame a physics body on this bone follows, or why it has none.
    pub rigid: Result<BoneTransform, String>,
}

/// Motion accumulated from the clip's start to the frame's time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipRootMotionPreview {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
}

pub struct ClipPreviewPlayer {
    server: AssetServer,
    clip_id: AssetId,
    skeleton_id: AssetId,
    clip: Arc<AnimationClip3D>,
    skeleton: Result<Arc<Skeleton3D>, String>,
    segments: Vec<Arc<ClipSegment>>,
    /// The server resolves an asset only while a handle to it is alive.
    _handles: LoadedHandles,
    scratch: ClipSamplingScratch,
    pose: PoseBuffer,
    model_space: Vec<Mat4>,
    skinning: Vec<Mat4>,
}

struct LoadedHandles {
    _clip: Handle<AnimationClip3D>,
    _skeleton: Option<Handle<Skeleton3D>>,
    _segments: Vec<Handle<ClipSegment>>,
}

impl fmt::Debug for ClipPreviewPlayer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClipPreviewPlayer")
            .field("clip_id", &self.clip_id)
            .field("skeleton_id", &self.skeleton_id)
            .finish_non_exhaustive()
    }
}

/// Failure loading an animation clip or one of its segments for preview.
#[derive(Debug, thiserror::Error)]
pub enum ClipPreviewLoadError {
    #[error("{source}")]
    ReadAsset {
        id: AssetId,
        type_name: &'static str,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("Cannot load {type_name} {id}: {source}")]
    DecodeAsset {
        id: AssetId,
        type_name: &'static str,
        #[source]
        source: Arc<AssetError>,
    },
    #[error("Cannot load {type_name} {id}.")]
    UnavailableAsset { id: AssetId, type_name: &'static str },
}

impl ClipPreviewPlayer {
    /// Load the clip, every segment it streams from, and its skeleton into a
    /// server of its own. `read` answers an asset's imported bytes, and
    /// `undecodable` hears of each whose bytes do not decode, with the
    /// message the load fails with. A clip without a usable skeleton still
    /// loads: its curves and events can be inspected, and the pose says what
    /// is missing.
    pub fn load(
        clip_id: AssetId,
        skeleton_choice: Option<AssetId>,
        read: &mut dyn FnMut(AssetId, &'static str) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>>,
        undecodable: &mut dyn FnMut(AssetId, &str),
    ) -> Result<Self, ClipPreviewLoadError> {
        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        server.register_loader(ClipSegmentLoader);
        server.register_loader(Skeleton3DLoader);
        let (clip_handle, clip) = load_asset::<AnimationClip3D>(&server, clip_id, read, undecodable)?;
        let mut segments = Vec::new();
        let mut segment_handles = Vec::new();
        if let ClipTrackStorage::Segmented(index) = acacia_animation3d::engine::clip_tracks(&clip) {
            for reference in index.segments() {
                let (handle, segment) = load_asset::<ClipSegment>(&server, reference.id, read, undecodable)?;
                segment_handles.push(handle);
                segments.push(segment);
            }
        }
        let skeleton_id = skeleton_choice.unwrap_or_else(|| acacia_animation3d::engine::clip_skeleton_id(&clip));
        let (skeleton_handle, skeleton) = if skeleton_id == AssetId::NIL {
            (
                None,
                Err("This clip names no skeleton. Choose a preview skeleton.".to_string()),
            )
        } else {
            match load_asset::<Skeleton3D>(&server, skeleton_id, read, undecodable) {
                Ok((handle, skeleton)) => (Some(handle), Ok(skeleton)),
                Err(error) => (None, Err(error.to_string())),
            }
        };
        Ok(Self {
            server,
            clip_id,
            skeleton_id,
            clip,
            skeleton,
            segments,
            _handles: LoadedHandles {
                _clip: clip_handle,
                _skeleton: skeleton_handle,
                _segments: segment_handles,
            },
            scratch: ClipSamplingScratch::default(),
            pose: PoseBuffer { transforms: Vec::new() },
            model_space: Vec::new(),
            skinning: Vec::new(),
        })
    }

    pub fn clip(&self) -> &AnimationClip3D {
        &self.clip
    }

    pub fn skeleton(&self) -> Option<&Skeleton3D> {
        self.skeleton.as_ref().ok().map(Arc::as_ref)
    }

    /// Every set of tracks the clip holds: its own, or one per segment in time
    /// order.
    pub fn tracks(&self) -> Vec<&ClipTracks> {
        match acacia_animation3d::engine::clip_tracks(&self.clip) {
            ClipTrackStorage::Resident(tracks) => vec![tracks],
            ClipTrackStorage::Segmented(_) => self.segments.iter().map(|segment| segment.tracks()).collect(),
        }
    }

    pub fn facts(&self) -> ClipPreviewFacts {
        let clip = &self.clip;
        let tracks = self.tracks();
        let skeleton = match &self.skeleton {
            Ok(skeleton) => crate::project::inspect_skeleton(skeleton),
            Err(error) => Err(error.clone()),
        };
        let bone_tracks = tracks.first().map_or(0, |tracks| tracks.bones.len());
        let morph_tracks = tracks.first().map_or(0, |tracks| tracks.morphs.len());
        let storage = storage_label(clip, &tracks);
        let diagnostics = clip_diagnostics(clip, self.skeleton(), &tracks);
        let root_motion_trail = root_motion_trail(clip);
        let (bounds_min, bounds_max) = bounds(skeleton.as_ref().ok(), &root_motion_trail);
        ClipPreviewFacts {
            duration: clip.duration(),
            sample_rate: clip.sample_rate(),
            loop_label: match acacia_animation3d::engine::clip_loop_mode(clip) {
                LoopMode::Once => "Once",
                LoopMode::Loop => "Loop",
                LoopMode::PingPong => "Ping-pong",
            },
            storage,
            skeleton_id: (self.skeleton_id != AssetId::NIL).then_some(self.skeleton_id),
            skeleton,
            bone_tracks,
            morph_tracks,
            tags: acacia_animation3d::engine::clip_tags(clip)
                .iter()
                .map(tag_fact)
                .collect(),
            markers: acacia_animation3d::engine::clip_sync_markers(clip)
                .iter()
                .map(|marker| (marker.name.clone(), marker.time))
                .collect(),
            root_motion_trail,
            bounds_min,
            bounds_max,
            diagnostics,
        }
    }

    /// Evaluate the clip at `cursor` as an animator's sampler would: resolve
    /// it against its skeleton, then read pose and morphs from the resident,
    /// compressed or streamed tracks that time falls in.
    pub fn sample(&mut self, cursor: f32) -> ClipPreviewFrame {
        let time = acacia_animation3d::engine::clip_wrap_time(&self.clip, cursor);
        self.scratch.streams.begin_frame();
        let (pose, morphs) = self.sample_outputs(time);
        self.scratch.streams.finish_frame();
        let root_motion = acacia_animation3d::engine::clip_root_motion(&self.clip).map(|_| {
            let delta = acacia_animation3d::engine::clip_root_motion_delta(&self.clip, 0.0, time);
            ClipRootMotionPreview {
                translation: delta.translation.to_array(),
                rotation: delta.rotation.to_array(),
            }
        });
        ClipPreviewFrame {
            time,
            pose,
            morphs,
            root_motion,
        }
    }

    fn sample_outputs(&mut self, time: f32) -> (Result<ClipPosePreview, String>, Vec<(String, f32)>) {
        let source = match AnimationClipSource::from(self.clip_id).resolve(&self.server, self.skeleton_id) {
            Ok(source) => source,
            Err(error) => return (Err(error.to_string()), Vec::new()),
        };
        let mut morphs = Vec::new();
        let read = source.sample_morphs(time, &mut self.scratch, |name, weight| {
            morphs.push((name.to_string(), weight));
        });
        if let Err(error) = read {
            return (Err(error.to_string()), morphs);
        }
        let skeleton = match &self.skeleton {
            Ok(skeleton) => skeleton,
            Err(error) => return (Err(error.clone()), morphs),
        };
        if let Err(error) = source.sample(skeleton, time, &mut self.pose, &mut self.scratch) {
            return (Err(error.to_string()), morphs);
        }
        compute_skinning_matrices_into(
            skeleton,
            &self.pose.transforms,
            &mut self.model_space,
            &mut self.skinning,
        );
        let bones = self
            .pose
            .transforms
            .iter()
            .zip(&self.model_space)
            .zip(&self.skinning)
            .zip(acacia_animation3d::engine::skeleton_bone_names(skeleton))
            .map(|(((local, model), skinning), name)| ClipBoneOutput {
                local: *local,
                model: model.to_cols_array(),
                skinning: skinning.to_cols_array(),
                rigid: decompose(*model, name).map_err(|error| error.to_string()),
            })
            .collect();
        let pose = ClipPosePreview {
            parents: acacia_animation3d::engine::skeleton_parent_indices(skeleton)
                .iter()
                .map(|parent| usize::try_from(*parent).ok())
                .collect(),
            bones,
        };
        (Ok(pose), morphs)
    }
}

fn load_asset<T: Asset>(
    server: &AssetServer,
    id: AssetId,
    read: &mut dyn FnMut(AssetId, &'static str) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>>,
    undecodable: &mut dyn FnMut(AssetId, &str),
) -> Result<(Handle<T>, Arc<T>), ClipPreviewLoadError> {
    let bytes = read(id, T::TYPE_NAME).map_err(|source| ClipPreviewLoadError::ReadAsset {
        id,
        type_name: T::TYPE_NAME,
        source,
    })?;
    let handle = server.load_from_bytes::<T>(id, &bytes);
    let asset = handle
        .get()
        .ok_or_else(|| match acacia_loader::engine::handle_error(&handle) {
            Some(error) => {
                let err = ClipPreviewLoadError::DecodeAsset {
                    id,
                    type_name: T::TYPE_NAME,
                    source: error.clone(),
                };
                if matches!(*error, AssetError::Deserialize(_)) {
                    undecodable(id, &err.to_string());
                }
                err
            }
            None => ClipPreviewLoadError::UnavailableAsset {
                id,
                type_name: T::TYPE_NAME,
            },
        })?;
    Ok((handle, asset))
}

fn tag_fact(tag: &AnimationTag) -> ClipTagFact {
    let mut payload_keys = match acacia_animation_core::engine::animation_tag_payload(tag) {
        TagPayload::None => Vec::new(),
        TagPayload::Map(values) => values.keys().cloned().collect(),
    };
    payload_keys.sort();
    ClipTagFact {
        name: tag.name.clone(),
        start_time: acacia_animation_core::engine::animation_tag_start_time(tag),
        end_time: acacia_animation_core::engine::animation_tag_end_time(tag),
        payload_keys,
    }
}

fn storage_label(clip: &AnimationClip3D, tracks: &[&ClipTracks]) -> String {
    let compressed = tracks.iter().any(|tracks| {
        tracks.bones.iter().any(|track| {
            acacia_curve::engine::curve_is_compressed(&track.translations)
                || acacia_curve::engine::curve_is_compressed(&track.rotations)
                || acacia_curve::engine::curve_is_compressed(&track.scales)
        }) || tracks
            .morphs
            .iter()
            .any(|track| acacia_curve::engine::curve_is_compressed(&track.weights))
    });
    let form = if compressed {
        "Compressed curves"
    } else {
        "Uncompressed curves"
    };
    match acacia_animation3d::engine::clip_tracks(clip) {
        ClipTrackStorage::Resident(_) => form.to_string(),
        ClipTrackStorage::Segmented(index) => {
            format!("{form}, streamed in {} segments", index.segments().len())
        }
    }
}

fn root_motion_trail(clip: &AnimationClip3D) -> Vec<[f32; 3]> {
    if acacia_animation3d::engine::clip_root_motion(clip).is_none() || clip.duration() <= 0.0 {
        return Vec::new();
    }
    let last = (ROOT_MOTION_TRAIL - 1) as f32;
    (0..ROOT_MOTION_TRAIL)
        .map(|step| {
            let time = clip.duration() * step as f32 / last;
            acacia_animation3d::engine::clip_root_motion_delta(clip, 0.0, time)
                .translation
                .to_array()
        })
        .collect()
}

/// Fixed per clip, so markers keep their size and the framing holds while the
/// pose moves.
fn bounds(skeleton: Option<&SkeletonPoseView>, trail: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut min = skeleton.map_or(Vec3::ZERO, |pose| Vec3::from_array(pose.bounds_min));
    let mut max = skeleton.map_or(Vec3::ZERO, |pose| Vec3::from_array(pose.bounds_max));
    for point in trail {
        min = min.min(Vec3::from_array(*point));
        max = max.max(Vec3::from_array(*point));
    }
    (min.to_array(), max.to_array())
}

/// What makes this clip play differently from what it appears to author.
pub fn clip_diagnostics(clip: &AnimationClip3D, skeleton: Option<&Skeleton3D>, tracks: &[&ClipTracks]) -> Vec<String> {
    let mut found = Vec::new();
    let duration = clip.duration();
    if duration <= 0.0 {
        found.push("This clip has no duration, so it cannot play.".to_string());
    }
    if let Some(skeleton) = skeleton {
        let bones = acacia_animation3d::engine::skeleton_bone_names(skeleton).len();
        let mut beyond: Vec<_> = tracks
            .iter()
            .flat_map(|tracks| &tracks.bones)
            .map(|track| track.bone_index)
            .filter(|bone| usize::from(*bone) >= bones)
            .collect();
        beyond.sort_unstable();
        beyond.dedup();
        if !beyond.is_empty() {
            found.push(format!(
                "Tracks for bones {beyond:?} are beyond this skeleton's {bones} bones, so they do nothing."
            ));
        }
        if let AdditiveMode::Additive { reference } = acacia_animation3d::engine::clip_additive(clip) {
            let pose = match reference {
                AdditiveReference::BindPose => None,
                AdditiveReference::FirstFrame { pose } | AdditiveReference::AnimationRef { pose, .. } => Some(pose),
            };
            if let Some(pose) = pose.filter(|pose| pose.len() != bones) {
                found.push(format!(
                    "The additive reference pose has {} bones; this skeleton has {bones}.",
                    pose.len()
                ));
            }
        }
    }
    for tag in acacia_animation3d::engine::clip_tags(clip) {
        if acacia_animation_core::engine::animation_tag_start_time(tag) < 0.0
            || acacia_animation_core::engine::animation_tag_end_time(tag) > duration
        {
            found.push(format!("Tag {} runs outside the clip's {:.3} s.", tag.name, duration));
        }
    }
    for marker in acacia_animation3d::engine::clip_sync_markers(clip) {
        if marker.time < 0.0 || marker.time > duration {
            found.push(format!(
                "Sync marker {} is outside the clip's {:.3} s.",
                marker.name, duration
            ));
        }
    }
    found
}
