//! Slot pools and background publisher for Play frame rings. A GPU-backed ring
//! copies each drawn frame into a shared slot texture on the GPU; a
//! memory-backed ring copies each drawn frame into one of its pre-allocated
//! readback buffers and maps it on the publisher thread, so Play never stalls
//! on GPU readback.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use acacia_editor_play::PlayError;
use acacia_editor_play::frame_handles::{FRAME_SLOT_USAGE, SharedFrameSlots};
use acacia_editor_play::frame_ring::{FRAME_RING_SLOTS, FrameRing};
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{Buffer, CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo, Texture};
use acacia_rhi::{
    BufferDataLayout, BufferDescriptor, BufferUsages, Extent3d, MemoryIntent, Origin3d, SubmissionId, TextureAspect,
};

pub(super) enum FrameSlots {
    Gpu(GpuSlots),
    Memory(MemorySlots),
}

impl FrameSlots {
    pub(super) fn copy(&self, gpu: &GpuDevice, ring: &FrameRing, frame: &Texture) -> Result<(), PlayError> {
        match self {
            Self::Gpu(slots) => slots.copy(gpu, ring, frame),
            Self::Memory(slots) => slots.copy(gpu, ring, frame),
        }
    }

    pub(super) fn flush(&self) {
        match self {
            Self::Gpu(slots) => slots.flush(),
            Self::Memory(slots) => slots.flush(),
        }
    }
}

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
            .filter(|shared| shared.descriptor == ring.descriptor())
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
        let descriptor = crate::frame_slots::slot_descriptor(
            ring.descriptor().texture_size(),
            ring.descriptor().texture_format(),
            FRAME_SLOT_USAGE,
        );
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
        let worker_gpu = gpu.clone();
        let worker_ring = Arc::clone(ring);
        Ok(Self {
            textures,
            publisher: Publisher::spawn_worker(move |slot, submission| match worker_gpu.wait_for(submission) {
                Ok(_) => {
                    worker_ring.commit_slot(slot);
                }
                // A lost device fails the session's next submission too; the
                // slot just goes back unshown.
                Err(_) => worker_ring.abandon_slot(slot),
            })?,
        })
    }

    /// Copy `frame` into a free slot and hand the copy to the publisher. With
    /// every slot taken the frame is dropped.
    pub(super) fn copy(&self, gpu: &GpuDevice, ring: &FrameRing, frame: &Texture) -> Result<(), PlayError> {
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
                if !self.publisher.ask(Job::Publish(slot, submission)) {
                    ring.abandon_slot(slot);
                }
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

/// Pre-allocated staging buffers for one memory-backed ring, and the publisher
/// thread that maps completed copies into the ring without stalling Play.
pub(super) struct MemorySlots {
    buffers: Arc<Vec<Buffer>>,
    busy: Arc<[AtomicBool; FRAME_RING_SLOTS]>,
    publisher: Publisher,
}

impl MemorySlots {
    pub(super) fn new(gpu: &GpuDevice, ring: &Arc<FrameRing>) -> Result<Self, PlayError> {
        let byte_len = u64::from(ring.row_stride()) * u64::from(ring.height());
        let descriptor = BufferDescriptor::labeled(
            "play frame readback slot",
            byte_len,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        )
        .with_memory(MemoryIntent::CpuReadback);
        let buffers = Arc::new(
            (0..FRAME_RING_SLOTS)
                .map(|_| gpu.create_buffer(&descriptor))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| PlayError::backend(format!("failed to create play frame readback buffer: {error}")))?,
        );
        let busy: Arc<[AtomicBool; FRAME_RING_SLOTS]> = Arc::new(std::array::from_fn(|_| AtomicBool::new(false)));
        let worker_gpu = gpu.clone();
        let worker_ring = Arc::clone(ring);
        let worker_buffers = Arc::clone(&buffers);
        let worker_busy = Arc::clone(&busy);
        let publisher = Publisher::spawn_worker(move |slot, submission| {
            // No ring write slot is claimed until mapping succeeds, and a lost
            // device fails the session's next submission too.
            let _ = pollster::block_on(worker_gpu.map_buffer(
                &worker_buffers[slot],
                0..byte_len,
                Some(submission),
                |mapped| {
                    if let Some(mut write) = worker_ring.begin_write() {
                        write.bytes_mut()[..mapped.len()].copy_from_slice(mapped);
                        write.commit();
                    }
                },
            ));
            worker_busy[slot].store(false, Ordering::Release);
        })?;
        Ok(Self {
            buffers,
            busy,
            publisher,
        })
    }

    pub(super) fn copy(&self, gpu: &GpuDevice, ring: &FrameRing, frame: &Texture) -> Result<(), PlayError> {
        let Some(slot) = self.claim_free_slot() else {
            return Ok(());
        };
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("play frame readback copy"),
        });
        encoder.copy_texture_to_buffer(
            whole(frame),
            TexelCopyBufferInfo {
                buffer: &self.buffers[slot],
                layout: BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(ring.row_stride()),
                    rows_per_image: Some(ring.height()),
                },
            },
            Extent3d {
                width: ring.width(),
                height: ring.height(),
                depth_or_array_layers: 1,
            },
        );
        match gpu.submit(encoder.finish()) {
            Ok(submission) => {
                if !self.publisher.ask(Job::Publish(slot, submission)) {
                    self.busy[slot].store(false, Ordering::Release);
                }
                Ok(())
            }
            Err(error) => {
                self.busy[slot].store(false, Ordering::Release);
                Err(PlayError::backend(format!(
                    "failed to copy the presented frame into its readback slot: {error}"
                )))
            }
        }
    }

    pub(super) fn flush(&self) {
        self.publisher.flush();
    }

    fn claim_free_slot(&self) -> Option<usize> {
        (0..FRAME_RING_SLOTS).find(|&index| {
            self.busy[index]
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        })
    }

    #[cfg(test)]
    pub(super) fn set_all_busy_for_test(&self, value: bool) {
        for flag in self.busy.iter() {
            flag.store(value, Ordering::Release);
        }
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

/// Publishes each frame in the order its copy was submitted, and stops once
/// its ring is no longer presented.
struct Publisher {
    jobs: Option<mpsc::Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

/// What the publisher thread does next, in the order it was asked.
enum Job {
    /// Publish the slot once the submission that copies into it has run.
    Publish(usize, SubmissionId),
    /// Answer once every copy asked for before has been published.
    Flush(mpsc::Sender<()>),
}

impl Publisher {
    fn spawn_worker(mut on_publish: impl FnMut(usize, SubmissionId) + Send + 'static) -> Result<Self, PlayError> {
        let (jobs, asked) = mpsc::channel::<Job>();
        let thread = thread::Builder::new()
            .name("play-frame-publisher".to_string())
            .spawn(move || {
                for job in asked {
                    match job {
                        Job::Publish(slot, submission) => on_publish(slot, submission),
                        Job::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            })
            .map_err(|error| PlayError::backend(format!("failed to start the frame publisher: {error}")))?;
        Ok(Self {
            jobs: Some(jobs),
            thread: Some(thread),
        })
    }

    fn flush(&self) {
        let (done, flushed) = mpsc::channel();
        if self.ask(Job::Flush(done)) {
            // A publisher that stopped drops the sender, which ends the wait.
            let _ = flushed.recv();
        }
    }

    fn ask(&self, job: Job) -> bool {
        self.jobs.as_ref().is_some_and(|jobs| jobs.send(job).is_ok())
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
