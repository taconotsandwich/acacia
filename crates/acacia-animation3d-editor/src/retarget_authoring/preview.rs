use std::sync::Arc;

use acacia_animation3d::clip::streaming::{ClipSegment, ClipSegmentLoader};
use acacia_animation3d::clip_source::{ClipSamplingScratch, LoadedClipSource};
use acacia_animation3d::{AnimationClip3D, BoneTransform, PoseBuffer, Skeleton3D};
use acacia_core::AssetId;
use acacia_loader::{AssetServer, Handle};
use glam::{Mat4, Vec3};

use super::{RetargetAuthoringError, RetargetMapDocument};

#[derive(Debug, Clone, PartialEq)]
pub struct RetargetPoseFrame {
    pub parents: Vec<Option<usize>>,
    pub model_matrices: Vec<[f32; 16]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RetargetPosePreview {
    pub source: RetargetPoseFrame,
    pub target: RetargetPoseFrame,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

impl RetargetPosePreview {
    pub(crate) fn from_frames(source: RetargetPoseFrame, target: RetargetPoseFrame) -> Self {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for matrix in source.model_matrices.iter().chain(&target.model_matrices) {
            let position = Vec3::new(matrix[12], matrix[13], matrix[14]);
            min = min.min(position);
            max = max.max(position);
        }
        Self {
            source,
            target,
            bounds_min: min.to_array(),
            bounds_max: max.to_array(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RetargetPreviewSnapshot {
    pub clip_id: AssetId,
    pub time: f32,
    pub duration: f32,
    pub revision: u64,
    pub pose: Result<RetargetPosePreview, String>,
}

#[derive(Debug)]
pub(super) struct RetargetPreviewState {
    pub snapshot: RetargetPreviewSnapshot,
    player: Option<RetargetMotionPreview>,
}

impl RetargetPreviewState {
    pub fn new(clip_id: AssetId, time: f32, player: Result<RetargetMotionPreview, RetargetAuthoringError>) -> Self {
        let mut state = Self {
            snapshot: RetargetPreviewSnapshot {
                clip_id,
                time: crate::authoring_draft::finite_non_negative_time(time),
                duration: 0.0,
                revision: 0,
                pose: Err("Select an imported source clip.".into()),
            },
            player: None,
        };
        match player {
            Ok(player) => {
                state.snapshot.duration = player.duration();
                state.player = Some(player);
                if let Err(error) = state.scrub(state.snapshot.time.clamp(0.0, state.snapshot.duration)) {
                    state.snapshot.pose = Err(error.to_string());
                }
            }
            Err(error) => state.snapshot.pose = Err(error.to_string()),
        }
        state
    }

    pub fn scrub(&mut self, time: f32) -> Result<(), RetargetAuthoringError> {
        let player = self.player.as_mut().ok_or_else(|| {
            RetargetAuthoringError::RetargetSource(
                "Preview dependencies are unavailable; validate the map to reload them.".into(),
            )
        })?;
        let pose = player.sample(time)?;
        self.snapshot.time = time;
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.snapshot.pose = Ok(pose);
        Ok(())
    }
}

/// An isolated scrub preview. Sampling never advances gameplay clocks or emits events.
pub struct RetargetMotionPreview {
    clip: Arc<AnimationClip3D>,
    /// The clip on the skeleton it was authored for, and through the map.
    unmapped: LoadedClipSource<'static>,
    retargeted: LoadedClipSource<'static>,
    server: AssetServer,
    _segments: Vec<Handle<ClipSegment>>,
    source: Arc<Skeleton3D>,
    target: Arc<Skeleton3D>,
    source_pose: PoseBuffer,
    target_pose: PoseBuffer,
    scratch: ClipSamplingScratch,
}

impl std::fmt::Debug for RetargetMotionPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RetargetMotionPreview")
            .field("duration", &self.duration())
            .finish_non_exhaustive()
    }
}

impl RetargetMotionPreview {
    pub fn new(
        document: &RetargetMapDocument,
        source: Skeleton3D,
        target: Skeleton3D,
        clip: AnimationClip3D,
    ) -> Result<Self, RetargetAuthoringError> {
        if !clip.duration().is_finite() || clip.duration() < 0.0 {
            return Err(RetargetAuthoringError::RetargetSource(
                "preview clip has an invalid duration".into(),
            ));
        }
        let map = document.validate(&source, &target)?;
        let source = Arc::new(source);
        let target = Arc::new(target);
        let clip = Arc::new(clip);
        let unmapped = LoadedClipSource::from_assets(
            Arc::clone(&clip),
            acacia_animation3d::engine::clip_skeleton_id(&clip),
            None,
        )?;
        let retargeted = LoadedClipSource::from_assets(
            Arc::clone(&clip),
            document.descriptor().target_skeleton,
            Some((Arc::new(map), Arc::clone(&source))),
        )?;
        let mut server = AssetServer::new();
        server.register_loader(ClipSegmentLoader);
        Ok(Self {
            source_pose: PoseBuffer::from_rest_pose(&source),
            target_pose: PoseBuffer::from_rest_pose(&target),
            clip,
            unmapped,
            retargeted,
            server,
            _segments: Vec::new(),
            source,
            target,
            scratch: ClipSamplingScratch::default(),
        })
    }

    /// Load the imported segments a streamed clip reads its tracks from.
    /// Load the clip's `segments`. A segment that fails to load fails the
    /// preview; one whose bytes do not decode is also handed to
    /// `undecodable` with the message.
    pub fn with_segments(
        mut self,
        segments: Vec<(AssetId, Vec<u8>)>,
        undecodable: impl Fn(AssetId, &str),
    ) -> Result<Self, RetargetAuthoringError> {
        for (id, bytes) in segments {
            let segment = self.server.load_from_bytes::<ClipSegment>(id, &bytes);
            if let Some(error) = acacia_loader::engine::handle_error(&segment) {
                let message = format!("cannot decode clip segment {id}: {error}");
                if matches!(*error, acacia_loader::AssetError::Deserialize(_)) {
                    undecodable(id, &message);
                }
                return Err(RetargetAuthoringError::RetargetSource(message));
            }
            self._segments.push(segment);
        }
        Ok(self)
    }

    pub fn duration(&self) -> f32 {
        self.clip.duration()
    }

    pub fn sample(&mut self, time: f32) -> Result<RetargetPosePreview, RetargetAuthoringError> {
        if !time.is_finite() || time < 0.0 || time > self.duration() {
            return Err(RetargetAuthoringError::RetargetSource(
                "preview time must be within the clip duration".into(),
            ));
        }
        self.scratch.streams.begin_frame();
        let sampled = self.sample_poses(time);
        self.scratch.streams.finish_frame();
        sampled?;
        let source = pose_frame(&self.source, &self.source_pose.transforms)?;
        let target = pose_frame(&self.target, &self.target_pose.transforms)?;
        Ok(RetargetPosePreview::from_frames(source, target))
    }

    fn sample_poses(&mut self, time: f32) -> Result<(), RetargetAuthoringError> {
        self.unmapped.reading_segments_from(&self.server).sample(
            &self.source,
            time,
            &mut self.source_pose,
            &mut self.scratch,
        )?;
        self.retargeted.reading_segments_from(&self.server).sample(
            &self.target,
            time,
            &mut self.target_pose,
            &mut self.scratch,
        )?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/retarget_authoring/preview.rs"]
mod tests;

pub(crate) fn pose_frame(
    skeleton: &Skeleton3D,
    pose: &[BoneTransform],
) -> Result<RetargetPoseFrame, RetargetAuthoringError> {
    let mut matrices: Vec<Mat4> = Vec::with_capacity(pose.len());
    let mut parents = Vec::with_capacity(pose.len());
    let parent_indices = acacia_animation3d::engine::skeleton_parent_indices(skeleton);
    if pose.len() != parent_indices.len() {
        return Err(RetargetAuthoringError::RetargetSource(
            "sampled pose does not match its skeleton".into(),
        ));
    }
    for (index, transform) in pose.iter().enumerate() {
        let parent = parent_indices[index];
        let model = if parent == -1 {
            Mat4::IDENTITY
        } else {
            *usize::try_from(parent)
                .ok()
                .and_then(|index| matrices.get(index))
                .ok_or_else(|| {
                    RetargetAuthoringError::RetargetSource(format!("invalid preview parent at bone {index}"))
                })?
        };
        let matrix = model * transform.to_mat4();
        if !matrix.is_finite() {
            return Err(RetargetAuthoringError::RetargetSource(format!(
                "preview bone {index} has a nonfinite transform"
            )));
        }
        matrices.push(matrix);
        parents.push(usize::try_from(parent).ok());
    }
    Ok(RetargetPoseFrame {
        parents,
        model_matrices: matrices.iter().map(Mat4::to_cols_array).collect(),
    })
}
