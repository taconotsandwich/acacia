//! Submitting one decode or GPU copy and waiting for it with a bound.

use std::sync::Arc;
use std::time::Instant;

use acacia_video::decode::InterruptFlag;
use ash::vk;

use super::{FENCE_DEADLINE, FENCE_POLL, Session, SessionError, error};

#[derive(Clone, Copy)]
enum Queue {
    /// The decode queue the renderer opened for video.
    Video,
    /// The renderer's own queue, which copies pictures for a decode family that
    /// cannot transfer.
    Render,
}

#[derive(Clone, Copy)]
pub(super) enum SubmitMode {
    VideoOnly {
        wait_semaphore: Option<vk::Semaphore>,
        signal_semaphore: Option<vk::Semaphore>,
    },
    Handoff,
    RenderDirect,
}

impl Session {
    /// Submits the recorded command buffers and waits for the session's fence.
    pub(super) fn submit_and_wait(
        &mut self,
        mode: SubmitMode,
        interrupt: &Arc<InterruptFlag>,
    ) -> Result<(), SessionError> {
        let decode = [self.command_buffer];
        match mode {
            SubmitMode::VideoOnly {
                wait_semaphore,
                signal_semaphore,
            } => {
                let waits: [vk::Semaphore; 1];
                let wait_stages = [vk::PipelineStageFlags::ALL_COMMANDS];
                let signals: [vk::Semaphore; 1];
                let mut submit = vk::SubmitInfo::default().command_buffers(&decode);
                if let Some(wait) = wait_semaphore {
                    waits = [wait];
                    submit = submit.wait_semaphores(&waits).wait_dst_stage_mask(&wait_stages);
                }
                if let Some(signal) = signal_semaphore {
                    signals = [signal];
                    submit = submit.signal_semaphores(&signals);
                }
                self.submit(Queue::Video, submit, self.fence)?;
                self.in_flight = true;
                self.wait_for_fence(interrupt)
            }
            SubmitMode::RenderDirect => {
                let copy = self
                    .handoff
                    .as_ref()
                    .map(|handoff| [handoff.copy])
                    .ok_or_else(|| SessionError::Unsupported("render copy missing handoff".to_owned()))?;
                self.submit(
                    Queue::Render,
                    vk::SubmitInfo::default().command_buffers(&copy),
                    self.fence,
                )?;
                self.in_flight = true;
                self.wait_for_fence(interrupt)
            }
            SubmitMode::Handoff => {
                let handoff = self
                    .handoff
                    .as_ref()
                    .ok_or_else(|| SessionError::Unsupported("handoff requested without handoff".to_owned()))?;
                let (copy, give_back) = ([handoff.copy], [handoff.give_back]);
                let (released, returned) = ([handoff.released], [handoff.returned]);
                self.submit(
                    Queue::Video,
                    vk::SubmitInfo::default()
                        .command_buffers(&decode)
                        .signal_semaphores(&released),
                    vk::Fence::null(),
                )?;
                self.in_flight = true;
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
        }
    }

    fn submit(&self, queue: Queue, submit: vk::SubmitInfo<'_>, fence: vk::Fence) -> Result<(), SessionError> {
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
                self.interop
                    .device()
                    .wait_for_fences(&[self.fence], true, FENCE_POLL.as_nanos() as u64)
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
