// ---------------------------------------------------------------------------
// Alive-count readback
// ---------------------------------------------------------------------------

/// Frames between alive-count readbacks.
const READBACK_INTERVAL: u64 = 4;

/// One emitter's place in a readback: which plan frame the counts belong to
/// and how many sub-emitter pools follow its own.
#[derive(Debug, Clone, Copy)]
struct ReadbackEntry {
    id: GpuEmitterId,
    clear_generation: u32,
    frame: u64,
    children: u32,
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
/// a count can lag by a few frames. The web has no blocking map: there a
/// finishing emitter falls back to the longest lifetime any of its particles
/// can have.
#[derive(Default)]
struct AliveReadback {
    #[cfg(not(target_arch = "wasm32"))]
    worker: Option<ReadbackWorker>,
    in_flight: bool,
    /// Off, as on the web ([`GpuReadbackOff`]).
    off: bool,
}

/// Turns the alive-count readback off on a native device, so tests see the
/// completion the web gets.
pub(crate) struct GpuReadbackOff;

impl Resource for GpuReadbackOff {}

#[cfg(not(target_arch = "wasm32"))]
struct ReadbackJob {
    gpu: GpuDevice,
    staging: acacia_gpu::api::Buffer,
    bytes: u64,
    after: acacia_gpu::SubmissionId,
    entries: Vec<ReadbackEntry>,
}

#[cfg(not(target_arch = "wasm32"))]
struct ReadbackWorker {
    jobs: std::sync::mpsc::Sender<ReadbackJob>,
    results: std::sync::Mutex<std::sync::mpsc::Receiver<ReadbackResult>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl ReadbackWorker {
    fn spawn() -> Option<Self> {
        let (jobs, job_receiver) = std::sync::mpsc::channel::<ReadbackJob>();
        let (result_sender, results) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("acacia-particle-readback".to_string())
            .spawn(move || {
                while let Ok(job) = job_receiver.recv() {
                    let counts = pollster::block_on(job.gpu.read_buffer(
                        &job.staging,
                        0..job.bytes,
                        Some(job.after),
                    ))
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
    fn due(&self, frame: u64) -> bool {
        cfg!(not(target_arch = "wasm32"))
            && !self.off
            && !self.in_flight
            && frame.is_multiple_of(READBACK_INTERVAL)
    }

    /// The samples of a finished readback, if one finished.
    fn drain(&mut self) -> Vec<(GpuEmitterId, AliveSample)> {
        #[cfg(not(target_arch = "wasm32"))]
        {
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
        #[cfg(target_arch = "wasm32")]
        Vec::new()
    }

    /// Hand a copied-out staging buffer to the worker.
    #[cfg(not(target_arch = "wasm32"))]
    fn submit(
        &mut self,
        gpu: &GpuDevice,
        staging: acacia_gpu::api::Buffer,
        bytes: u64,
        after: acacia_gpu::SubmissionId,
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

/// Split a readback's counts into per-emitter samples. Counts above a
/// pool's capacity cannot happen; a short buffer yields no samples.
fn samples(entries: &[ReadbackEntry], counts: &[u32]) -> Vec<(GpuEmitterId, AliveSample)> {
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
                children: window[1..]
                    .iter()
                    .fold(0u32, |sum, count| sum.saturating_add(*count)),
            },
        ));
    }
    out
}
