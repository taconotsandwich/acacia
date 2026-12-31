use acacia_core::playback::PlaybackHandle;

use crate::clip::BoneSegments;
use crate::pose::PoseBuffer;
use crate::skeleton::{BoneTransform, Skeleton3D};

/// One sampler of a graph evaluation: a clip sampler by the state-blob offset
/// of its cursor, a montage by its playback. Samplers of one clip hold poses
/// independently, and two playbacks fading on one slot do too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipSampler {
    Cursor(u32),
    Montage(PlaybackHandle),
}

/// The last pose each sampler produced, shown while its next pose segment
/// streams in, and the curve segments it was read through. Presentation
/// scratch only: entries a frame does not use are dropped, and a different
/// evaluation skeleton or bone LOD drops them all.
#[derive(Default)]
pub(super) struct HeldPoses {
    skeleton: usize,
    /// One entry a sampler, few enough in a graph that a scan finds one sooner than a hash.
    poses: Vec<HeldPose>,
}

struct HeldPose {
    sampler: ClipSampler,
    transforms: Vec<BoneTransform>,
    segments: Vec<BoneSegments>,
    used: bool,
}

impl HeldPoses {
    pub(super) fn reset_cursor(&mut self, offset: u32) {
        self.poses.retain(|held| held.sampler != ClipSampler::Cursor(offset));
    }

    pub(super) fn begin_frame(&mut self) {
        for held in &mut self.poses {
            held.used = false;
        }
    }

    pub(super) fn finish_frame(&mut self) {
        self.poses.retain(|held| held.used);
    }

    /// Keeps `pose` and takes back the `segments` it was read through.
    pub(super) fn store(
        &mut self,
        sampler: ClipSampler,
        skeleton: &Skeleton3D,
        pose: &PoseBuffer,
        segments: &mut Vec<BoneSegments>,
    ) {
        self.bind(skeleton);
        if let Some(held) = self.get_mut(sampler) {
            held.transforms.clone_from(&pose.transforms);
            std::mem::swap(&mut held.segments, segments);
            held.used = true;
        } else {
            self.poses.push(HeldPose {
                sampler,
                transforms: pose.transforms.clone(),
                segments: std::mem::take(segments),
                used: true,
            });
        }
    }

    /// Swaps `segments` with those `sampler` keeps: lent before it samples and given back
    /// after, which allocates nothing while the same samplers play.
    pub(super) fn exchange_segments(&mut self, sampler: ClipSampler, segments: &mut Vec<BoneSegments>) {
        if let Some(held) = self.get_mut(sampler) {
            std::mem::swap(&mut held.segments, segments);
        }
    }

    /// Writes the held pose into `pose`; false when this sampler holds none
    /// for the current layout.
    pub(super) fn restore(&mut self, sampler: ClipSampler, skeleton: &Skeleton3D, pose: &mut PoseBuffer) -> bool {
        self.bind(skeleton);
        match self.get_mut(sampler) {
            Some(held) if held.transforms.len() == pose.transforms.len() => {
                pose.transforms.copy_from_slice(&held.transforms);
                held.used = true;
                true
            }
            _ => false,
        }
    }

    fn get_mut(&mut self, sampler: ClipSampler) -> Option<&mut HeldPose> {
        self.poses.iter_mut().find(|held| held.sampler == sampler)
    }

    fn bind(&mut self, skeleton: &Skeleton3D) {
        let identity = std::ptr::from_ref(skeleton).addr();
        if identity != self.skeleton {
            self.skeleton = identity;
            self.poses.clear();
        }
    }
}

impl super::ClipSamplingScratch {
    /// A fresh scratch that keeps only this one's held poses.
    pub(crate) fn held_poses_only(self) -> Self {
        Self {
            held: self.held,
            ..Self::default()
        }
    }
}

#[cfg(test)]
#[path = "../tests/clip_source_segments.rs"]
mod tests;
