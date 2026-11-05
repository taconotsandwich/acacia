use acacia_rhi::{AccessPlan, RhiError, RhiResult, SubmissionId, SurfaceFrameHandle};
use ash::vk;

use super::{
    device::{VulkanDevice, lock},
    surface_types::{FrameSubmissionState, SurfaceFrameSynchronization, SurfaceFrameTable},
};

pub(super) struct SurfaceSubmission {
    pub waits: Vec<vk::Semaphore>,
    pub signals: Vec<vk::Semaphore>,
    pub presentations: Vec<SurfaceFrameSynchronization>,
    frames: Vec<(SurfaceFrameHandle, bool)>,
}

impl SurfaceSubmission {
    pub fn for_access_plan(
        device: &VulkanDevice,
        plan: &AccessPlan,
        present: &[SurfaceFrameHandle],
    ) -> RhiResult<Self> {
        let mut touched = Vec::new();
        for access in &plan.textures {
            let texture = lock(&device.textures).get_cloned(access.texture)?;
            let token = *lock(&texture.surface_frame);
            if let Some(token) = token {
                touched.push(token);
            }
        }
        Self::prepare(&device.surface_frames, &touched, present)
    }

    fn prepare(
        frames: &SurfaceFrameTable,
        touched: &[SurfaceFrameHandle],
        present: &[SurfaceFrameHandle],
    ) -> RhiResult<Self> {
        let mut submission = Self {
            waits: Vec::new(),
            signals: Vec::new(),
            presentations: Vec::new(),
            frames: Vec::new(),
        };
        for token in touched.iter().chain(present).copied() {
            if submission.frames.iter().any(|(frame, _)| *frame == token) {
                continue;
            }
            let frame = frames.get(token)?;
            if matches!(frame.submission, FrameSubmissionState::Ready(_)) {
                return Err(RhiError::InvalidDescriptor {
                    object: "surface submission",
                    reason: "cannot submit more work after a frame's final presentation submission"
                        .into(),
                });
            }
            if matches!(frame.submission, FrameSubmissionState::Acquired) {
                submission.waits.push(frame.synchronization.image_available);
            }
            let finalize = present.contains(&token);
            if finalize {
                submission
                    .signals
                    .push(frame.synchronization.rendering_finished);
                submission.presentations.push(frame.synchronization);
            }
            submission.frames.push((token, finalize));
        }
        Ok(submission)
    }

    pub fn commit(self, frames: &SurfaceFrameTable, id: SubmissionId) {
        for (token, finalize) in self.frames {
            frames.submitted(
                token,
                if finalize {
                    FrameSubmissionState::Ready(id)
                } else {
                    FrameSubmissionState::Rendering(id)
                },
            );
        }
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/surface_submission/mod.rs"]
mod tests;
