use std::sync::Arc;

use acacia_animation3d::clip_source::{ClipSampleError, ClipSamplingScratch, LoadedClipSource};
use acacia_animation3d::{AnimationClip3D, BoneTransform, PoseBuffer, Skeleton};
use acacia_core::AssetId;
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
    pub fn new(
        clip_id: AssetId,
        time: f32,
        player: Result<RetargetMotionPreview, RetargetAuthoringError>,
    ) -> Self {
        let mut state = Self {
            snapshot: RetargetPreviewSnapshot {
                clip_id,
                time: if time.is_finite() { time.max(0.0) } else { 0.0 },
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
                if let Err(error) =
                    state.scrub(state.snapshot.time.clamp(0.0, state.snapshot.duration))
                {
                    state.snapshot.pose = Err(error.to_string());
                }
            }
            Err(error) => state.snapshot.pose = Err(error.to_string()),
        }
        state
    }

    pub fn scrub(&mut self, time: f32) -> Result<(), RetargetAuthoringError> {
        let player = self.player.as_mut().ok_or_else(|| {
            RetargetAuthoringError::Source(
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
    clip: LoadedClipSource<'static>,
    source: Arc<Skeleton>,
    target: Arc<Skeleton>,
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
        source: Skeleton,
        target: Skeleton,
        clip: AnimationClip3D,
    ) -> Result<Self, RetargetAuthoringError> {
        if !clip.duration.is_finite() || clip.duration < 0.0 {
            return Err(RetargetAuthoringError::Source(
                "preview clip has an invalid duration".into(),
            ));
        }
        let map = document.validate(&source, &target)?;
        let source = Arc::new(source);
        let target = Arc::new(target);
        let clip = LoadedClipSource::from_assets(
            Arc::new(clip),
            document.descriptor().target_skeleton,
            Some((Arc::new(map), Arc::clone(&source))),
        )?;
        Ok(Self {
            source_pose: PoseBuffer::from_rest_pose(&source),
            target_pose: PoseBuffer::from_rest_pose(&target),
            clip,
            source,
            target,
            scratch: ClipSamplingScratch::default(),
        })
    }

    pub fn duration(&self) -> f32 {
        self.clip.clip.duration
    }

    pub fn sample(&mut self, time: f32) -> Result<RetargetPosePreview, RetargetAuthoringError> {
        if !time.is_finite() || time < 0.0 || time > self.duration() {
            return Err(RetargetAuthoringError::Source(
                "preview time must be within the clip duration".into(),
            ));
        }
        self.source_pose
            .transforms
            .clone_from(&self.source.rest_pose);
        self.clip
            .clip
            .sample(time, &self.source, &mut self.source_pose)
            .map_err(ClipSampleError::from)?;
        self.clip
            .sample(&self.target, time, &mut self.target_pose, &mut self.scratch)?;
        let source = pose_frame(&self.source, &self.source_pose.transforms)?;
        let target = pose_frame(&self.target, &self.target_pose.transforms)?;
        Ok(RetargetPosePreview::from_frames(source, target))
    }
}

#[cfg(test)]
#[path = "../tests/retarget_authoring/preview.rs"]
mod tests;

pub(crate) fn pose_frame(
    skeleton: &Skeleton,
    pose: &[BoneTransform],
) -> Result<RetargetPoseFrame, RetargetAuthoringError> {
    let mut matrices: Vec<Mat4> = Vec::with_capacity(pose.len());
    let mut parents = Vec::with_capacity(pose.len());
    if pose.len() != skeleton.parent_indices.len() {
        return Err(RetargetAuthoringError::Source(
            "sampled pose does not match its skeleton".into(),
        ));
    }
    for (index, transform) in pose.iter().enumerate() {
        let parent = skeleton.parent_indices[index];
        let model = if parent == -1 {
            Mat4::IDENTITY
        } else {
            *usize::try_from(parent)
                .ok()
                .and_then(|index| matrices.get(index))
                .ok_or_else(|| {
                    RetargetAuthoringError::Source(format!(
                        "invalid preview parent at bone {index}"
                    ))
                })?
        };
        let matrix = model * transform.to_mat4();
        if !matrix.is_finite() {
            return Err(RetargetAuthoringError::Source(format!(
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
