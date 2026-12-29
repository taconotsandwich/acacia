use acacia_core::Resource;
use acacia_gpu::{GpuDevice, GpuError};

use crate::gpu::AliveSample;

use super::compute::GpuEmitterId;
use super::schedule::SlotScript;
use super::state::GpuParticleState;

// ---------------------------------------------------------------------------
// Alive-count readback
// ---------------------------------------------------------------------------

/// Frames between alive-count readbacks.
pub(super) const READBACK_INTERVAL: u64 = 4;

/// One emitter's place in a readback: which plan frame the counts belong to
/// and how many sub-emitter pools follow its own.
#[derive(Debug, Clone, Copy)]
pub(super) struct ReadbackEntry {
    pub(super) id: GpuEmitterId,
    pub(super) clear_generation: u32,
    pub(super) frame: u64,
    pub(super) children: u32,
}

/// The finished counts of one readback.
struct ReadbackResult {
    entries: Vec<ReadbackEntry>,
    /// One live count per pool: each entry's own, then its children's.
    counts: Result<Vec<u32>, GpuError>,
}

/// Reads each GPU emitter's live particle count back to the CPU, so a
/// finishing emitter learns when its last particle died and
/// `particle_count` reports the device's population.
///
/// The executor copies each pool's `instance_count` into one staging buffer
/// in the frame's submission; a persistent worker thread waits for that
/// submission and maps the staging buffer, so the frame never blocks. At
/// most one readback is in flight, one every [`READBACK_INTERVAL`] frames, so
/// a count can lag by a few frames. The web has no blocking map, so it has
/// no readback: there a finishing emitter falls back to the longest lifetime
/// any of its particles can have.
#[derive(Default)]
pub(super) struct AliveReadback {
    /// Frames executed, for the readback cadence.
    pub(super) frame: u64,
    worker: Option<ReadbackWorker>,
    pub(super) in_flight: bool,
    /// Off, as the web is ([`GpuReadbackOff`]).
    pub(super) off: bool,
}

/// Turns the alive-count readback off on a native device, so tests see the
/// completion the web gets.
pub(crate) struct GpuReadbackOff;

impl Resource for GpuReadbackOff {}

struct ReadbackJob {
    gpu: GpuDevice,
    staging: acacia_gpu::api::Buffer,
    bytes: u64,
    after: acacia_rhi::SubmissionId,
    entries: Vec<ReadbackEntry>,
}

struct ReadbackWorker {
    jobs: std::sync::mpsc::Sender<ReadbackJob>,
    results: std::sync::Mutex<std::sync::mpsc::Receiver<ReadbackResult>>,
}

impl ReadbackWorker {
    fn spawn() -> Option<Self> {
        let (jobs, job_receiver) = std::sync::mpsc::channel::<ReadbackJob>();
        let (result_sender, results) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("acacia-particle-readback".to_string())
            .spawn(move || {
                while let Ok(job) = job_receiver.recv() {
                    let counts = pollster::block_on(job.gpu.read_buffer(&job.staging, 0..job.bytes, Some(job.after)))
                        .map(|bytes| {
                            let (words, _) = bytes.as_chunks::<4>();
                            words.iter().map(|word| u32::from_le_bytes(*word)).collect()
                        });
                    let result = ReadbackResult {
                        entries: job.entries,
                        counts,
                    };
                    if result_sender.send(result).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| tracing::warn!(%error, "failed to start the particle readback thread"))
            .ok()?;
        Some(Self {
            jobs,
            results: std::sync::Mutex::new(results),
        })
    }
}

impl AliveReadback {
    /// Whether this frame should copy the counts out.
    pub(super) fn due(&self) -> bool {
        !self.off && !self.in_flight && self.frame.is_multiple_of(READBACK_INTERVAL)
    }

    /// The samples of a finished readback, if one finished.
    pub(super) fn drain(&mut self) -> Vec<(GpuEmitterId, AliveSample)> {
        let Some(worker) = self.worker.as_ref() else {
            return Vec::new();
        };
        let received = match worker.results.lock() {
            Ok(results) => results.try_recv().ok(),
            Err(_) => None,
        };
        let Some(result) = received else {
            return Vec::new();
        };
        self.in_flight = false;
        let counts = match result.counts {
            Ok(counts) => counts,
            Err(error) => {
                tracing::debug!(%error, "particle alive readback failed");
                return Vec::new();
            }
        };
        samples(&result.entries, &counts)
    }

    /// Hand a copied-out staging buffer to the worker.
    fn submit(
        &mut self,
        gpu: &GpuDevice,
        staging: acacia_gpu::api::Buffer,
        bytes: u64,
        after: acacia_rhi::SubmissionId,
        entries: Vec<ReadbackEntry>,
    ) {
        if self.worker.is_none() {
            self.worker = ReadbackWorker::spawn();
        }
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        let job = ReadbackJob {
            gpu: gpu.clone(),
            staging,
            bytes,
            after,
            entries,
        };
        self.in_flight = worker.jobs.send(job).is_ok();
    }
}

/// Submit the frame, first copying every executed pool's live count out
/// when a readback is due, and hand that copy to the worker.
pub(super) fn submit_with_readback(
    gpu: &GpuDevice,
    mut encoder: acacia_gpu::api::CommandEncoder,
    state: &mut GpuParticleState,
    scripts: &[SlotScript],
) -> Result<acacia_rhi::SubmissionId, GpuError> {
    let readback = if state.readback.due() {
        copy_alive_counts(gpu, &mut encoder, state, scripts)?
    } else {
        None
    };
    let submission = gpu.submit(encoder.finish())?;
    if let Some((staging, bytes, entries)) = readback {
        state.readback.submit(gpu, staging, bytes, submission, entries);
    }
    Ok(submission)
}

/// Copy every executed pool's live count into a fresh staging buffer.
fn copy_alive_counts(
    gpu: &GpuDevice,
    encoder: &mut acacia_gpu::api::CommandEncoder,
    state: &GpuParticleState,
    scripts: &[SlotScript],
) -> Result<Option<(acacia_gpu::api::Buffer, u64, Vec<ReadbackEntry>)>, GpuError> {
    let mut entries = Vec::new();
    let mut pools: Vec<&acacia_gpu::api::Buffer> = Vec::new();
    for script in scripts {
        let Some(slot) = state.slots.get(&script.id).filter(|slot| slot.last_frame > 0) else {
            continue;
        };
        let children: Vec<&acacia_gpu::api::Buffer> = slot
            .children
            .iter()
            .flatten()
            .map(|child| &*child.slot.pool.indirect)
            .collect();
        entries.push(ReadbackEntry {
            id: script.id,
            clear_generation: slot.clear_generation,
            frame: slot.last_frame,
            children: children.len() as u32,
        });
        pools.push(&*slot.main.pool.indirect);
        pools.extend(children);
    }
    if pools.is_empty() {
        return Ok(None);
    }
    let bytes = pools.len() as u64 * 4;
    let desc = acacia_rhi::BufferDescriptor::labeled(
        "acacia.particles.gpu.alive_readback",
        bytes,
        acacia_rhi::BufferUsages::MAP_READ | acacia_rhi::BufferUsages::COPY_DST,
    );
    let staging = gpu.create_buffer(&desc)?;
    for (index, indirect) in pools.into_iter().enumerate() {
        // `instance_count`, the pool's live particles after the frame.
        encoder.copy_buffer_to_buffer(indirect, 4, &staging, index as u64 * 4, 4);
    }
    Ok(Some((staging, bytes, entries)))
}

/// Split a readback's counts into per-emitter samples. Counts above a
/// pool's capacity cannot happen; a short buffer yields no samples.
pub(super) fn samples(entries: &[ReadbackEntry], counts: &[u32]) -> Vec<(GpuEmitterId, AliveSample)> {
    let mut at = 0usize;
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let pools = 1 + entry.children as usize;
        let Some(window) = counts.get(at..at + pools) else {
            break;
        };
        at += pools;
        out.push((
            entry.id,
            AliveSample {
                clear_generation: entry.clear_generation,
                frame: entry.frame,
                alive: window[0],
                children: window[1..].iter().fold(0u32, |sum, count| sum.saturating_add(*count)),
            },
        ));
    }
    out
}
