//! Submitting one decode or readback and waiting for it with a bound.

use std::sync::Arc;
use std::time::Instant;

use acacia_video::decode::InterruptFlag;
use ash::vk;

use super::{FENCE_DEADLINE, FENCE_POLL, Session, SessionError, error};

#[derive(Clone, Copy)]
enum Queue {
    /// The decode queue the renderer opened for video.
    Video,
    /// The renderer's own queue, which reads pictures back for a decode family
    /// that cannot transfer.
    Render,
}

impl Session {
    /// Submits the recorded command buffers and waits for the session's fence.
    pub(super) fn submit_and_wait(
        &mut self,
        interrupt: &Arc<InterruptFlag>,
    ) -> Result<(), SessionError> {
        let decode = [self.command_buffer];
        let handoff = self.handoff.as_ref().map(|handoff| {
            (
                handoff.copy,
                handoff.give_back,
                handoff.released,
                handoff.returned,
            )
        });
        let Some((copy, give_back, released, returned)) = handoff else {
            self.submit(
                Queue::Video,
                vk::SubmitInfo::default().command_buffers(&decode),
                self.fence,
            )?;
            self.in_flight = true;
            return self.wait_for_fence(interrupt);
        };
        let (copy, give_back) = ([copy], [give_back]);
        let (released, returned) = ([released], [returned]);
        self.submit(
            Queue::Video,
            vk::SubmitInfo::default()
                .command_buffers(&decode)
                .signal_semaphores(&released),
            vk::Fence::null(),
        )?;
        // From here only the fence says when the device is done with this
        // session's objects. A failed submit below leaves it unsignaled, so
        // the session refuses further work and Drop quarantines its objects.
        self.in_flight = true;
        // The copy's acquire waits at the transfer stage, where its layout
        // transition starts.
        let copy_waits = [vk::PipelineStageFlags::TRANSFER];
        self.submit(
            Queue::Render,
            vk::SubmitInfo::default()
                .wait_semaphores(&released)
                .wait_dst_stage_mask(&copy_waits)
                .command_buffers(&copy)
                .signal_semaphores(&returned),
            vk::Fence::null(),
        )?;
        let give_back_waits = [vk::PipelineStageFlags::ALL_COMMANDS];
        self.submit(
            Queue::Video,
            vk::SubmitInfo::default()
                .wait_semaphores(&returned)
                .wait_dst_stage_mask(&give_back_waits)
                .command_buffers(&give_back),
            self.fence,
        )?;
        self.wait_for_fence(interrupt)
    }

    fn submit(
        &self,
        queue: Queue,
        submit: vk::SubmitInfo<'_>,
        fence: vk::Fence,
    ) -> Result<(), SessionError> {
        let device = self.interop.device();
        // SAFETY: queue access is externally serialized by interop; every
        // command buffer is executable, every waited semaphore was signaled by
        // an earlier submission, and the fence, when present, is unsignaled.
        let operation = |queue| unsafe { device.queue_submit(queue, &[submit], fence) };
        let result = match queue {
            Queue::Video => self.interop.with_video_queue(operation),
            Queue::Render => self.interop.with_render_queue(operation),
        };
        result
            .ok_or_else(|| {
                SessionError::Unsupported(match queue {
                    Queue::Video => "renderer video queue disappeared".to_owned(),
                    Queue::Render => "renderer queue disappeared".to_owned(),
                })
            })?
            .map_err(|result| error::vk_error("vkQueueSubmit", result))
    }

    fn wait_for_fence(&mut self, interrupt: &Arc<InterruptFlag>) -> Result<(), SessionError> {
        let started = Instant::now();
        loop {
            if interrupt.is_set() {
                // Vulkan has no queue-submission cancellation primitive. The
                // caller must return promptly, while Drop quarantines resources
                // if this fence is still unsignaled.
                return Err(SessionError::Interrupted);
            }
            // SAFETY: the fence belongs to this device; the timeout is short
            // and finite so a driver that never signals cannot block forever.
            match unsafe {
                self.interop.device().wait_for_fences(
                    &[self.fence],
                    true,
                    FENCE_POLL.as_nanos() as u64,
                )
            } {
                Ok(()) => {
                    self.in_flight = false;
                    return Ok(());
                }
                Err(vk::Result::TIMEOUT) if started.elapsed() < FENCE_DEADLINE => {}
                Err(vk::Result::TIMEOUT) => {
                    return Err(SessionError::FenceTimeout {
                        milliseconds: FENCE_DEADLINE.as_millis() as u64,
                    });
                }
                Err(result) => {
                    return Err(error::vk_error("vkWaitForFences", result));
                }
            }
        }
    }
}
