//! A ring whose frames live in GPU textures the editor shares. The session
//! copies each frame it draws into a free slot's texture on its own GPU, and
//! a publisher thread marks the slot Ready once the GPU has run that copy, so
//! the game never waits on its frames reaching the editor.

use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};

use acacia_editor_play::frame_handles::{SharedFrameSlots, FRAME_SLOT_USAGE};
use acacia_editor_play::frame_ring::{FrameRing, FRAME_RING_SLOTS};
use acacia_editor_play::PlayError;
use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyTextureInfo, Texture, TextureDescriptor};
use acacia_gpu::{
    Extent3d, GpuDevice, Origin3d, SubmissionId, TextureAspect, TextureDimension, TextureFormat,
};

/// The slot textures of one ring, and the thread that publishes the frames
/// copied into them.
pub(super) struct GpuSlots {
    textures: Vec<Texture>,
    publisher: Publisher,
}

impl GpuSlots {
    /// Import the textures the editor shared for `ring`. The editor shares
    /// them for one ring only, so they are taken whatever the outcome.
    pub(super) fn import(
        gpu: &GpuDevice,
        ring: &Arc<FrameRing>,
        shared: Option<SharedFrameSlots>,
    ) -> Result<Self, PlayError> {
        let shared = shared
            .filter(|shared| shared.generation == ring.generation())
            .ok_or_else(|| {
                PlayError::FramesNotShared(format!(
                    "the editor shared no textures for the frame ring of generation {}",
                    ring.generation()
                ))
            })?;
        if shared.memories.len() != FRAME_RING_SLOTS {
            return Err(PlayError::FramesNotShared(format!(
                "the editor shared {} textures for a ring of {FRAME_RING_SLOTS} slots",
                shared.memories.len()
            )));
        }
        let descriptor = slot_descriptor(ring.width(), ring.height());
        let textures = shared
            .memories
            .into_iter()
            .map(|memory| gpu.import_shared_texture(&descriptor, memory))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| {
                PlayError::FramesNotShared(format!(
                    "the play session cannot use the editor's frame textures: {error}"
                ))
            })?;
        Ok(Self {
            textures,
            publisher: Publisher::spawn(gpu.clone(), Arc::clone(ring))?,
        })
    }

    /// Copy `frame` into a free slot and hand the copy to the publisher. With
    /// every slot taken the frame is dropped.
    pub(super) fn copy(
        &self,
        gpu: &GpuDevice,
        ring: &FrameRing,
        frame: &Texture,
    ) -> Result<(), PlayError> {
        let Some(slot) = ring.claim_write() else {
            return Ok(());
        };
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("play frame slot copy"),
        });
        encoder.copy_texture_to_texture(
            whole(frame),
            whole(&self.textures[slot]),
            Extent3d {
                width: ring.width(),
                height: ring.height(),
                depth_or_array_layers: 1,
            },
        );
        match gpu.submit(encoder.finish()) {
            Ok(submission) => {
                self.publisher.publish(ring, slot, submission);
                Ok(())
            }
            Err(error) => {
                ring.abandon_slot(slot);
                Err(PlayError::backend(format!(
                    "failed to copy the presented frame into its slot: {error}"
                )))
            }
        }
    }

    /// Wait until every frame copied so far is Ready in its slot, for an
    /// answer the editor reads the ring after, as a redraw is.
    pub(super) fn flush(&self) {
        self.publisher.flush();
    }
}

/// The texture behind each slot of a `width` x `height` ring that keeps its
/// frames on the GPU. The editor makes its textures with the same.
fn slot_descriptor(width: u32, height: u32) -> TextureDescriptor<'static> {
    TextureDescriptor {
        label: Some("play frame slot"),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8UnormSrgb,
        usage: FRAME_SLOT_USAGE,
        view_formats: &[],
    }
}

fn whole(texture: &Texture) -> TexelCopyTextureInfo<'_> {
    TexelCopyTextureInfo {
        texture,
        mip_level: 0,
        origin: Origin3d::default(),
        aspect: TextureAspect::All,
    }
}

/// Marks each slot Ready once the copy into it has run, in the order the
/// copies were submitted, and stops once its ring is no longer presented.
struct Publisher {
    jobs: Option<mpsc::Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

/// What the publisher thread does next, in the order it was asked.
enum Job {
    /// Mark the slot Ready once the submission that copies into it has run.
    Publish(usize, SubmissionId),
    /// Answer once every copy asked for before has been published.
    Flush(mpsc::Sender<()>),
}

impl Publisher {
    fn spawn(gpu: GpuDevice, ring: Arc<FrameRing>) -> Result<Self, PlayError> {
        let (jobs, asked) = mpsc::channel::<Job>();
        let thread = thread::Builder::new()
            .name("play-frame-publisher".to_string())
            .spawn(move || {
                for job in asked {
                    match job {
                        Job::Publish(slot, submission) => match gpu.wait_for(submission) {
                            Ok(_) => {
                                ring.commit_slot(slot);
                            }
                            // A lost device fails the session's next
                            // submission too; the slot just goes back unshown.
                            Err(_) => ring.abandon_slot(slot),
                        },
                        Job::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            })
            .map_err(|error| {
                PlayError::backend(format!("failed to start the frame publisher: {error}"))
            })?;
        Ok(Self {
            jobs: Some(jobs),
            thread: Some(thread),
        })
    }

    fn publish(&self, ring: &FrameRing, slot: usize, submission: SubmissionId) {
        if !self.ask(Job::Publish(slot, submission)) {
            ring.abandon_slot(slot);
        }
    }

    fn flush(&self) {
        let (done, flushed) = mpsc::channel();
        if self.ask(Job::Flush(done)) {
            // A publisher that stopped drops the sender, which ends the wait.
            let _ = flushed.recv();
        }
    }

    fn ask(&self, job: Job) -> bool {
        self.jobs
            .as_ref()
            .is_some_and(|jobs| jobs.send(job).is_ok())
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        // The thread finishes the copies already submitted, then stops.
        drop(self.jobs.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
