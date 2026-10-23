//! The ring of buffers a view's luminance goes back to the CPU through.

use std::future::Future;
use std::pin::pin;
use std::sync::{Mutex, PoisonError};
use std::task::{Context, Poll, Waker};

use acacia_gpu::api::{Buffer, BufferDescriptor, CommandEncoder};
use acacia_gpu::{BufferUsages, GpuDevice, GpuError, SubmissionId};

use super::{LuminanceHistogram, HISTOGRAM_BYTES};

/// How many frames of a view's luminance can be on their way to the CPU at
/// once. A frame that finds every buffer still in use measures nothing.
pub const LUMINANCE_READBACK_FRAMES: usize = 3;

/// The luminance one camera view measured, on its way back to the CPU: up to
/// [`LUMINANCE_READBACK_FRAMES`] histograms in flight and the latest one that
/// arrived. A view's features hold it in the view's state.
#[derive(Default)]
pub struct LuminanceMeter(Mutex<Ring>);

#[derive(Default)]
struct Ring {
    slots: Vec<Slot>,
    latest: Option<(SubmissionId, LuminanceHistogram)>,
    last_submitted: Option<SubmissionId>,
    fresh_after: Option<SubmissionId>,
}

struct Slot {
    histogram: Buffer,
    readback: Buffer,
    stage: Stage,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Free,
    /// Taken by the graph being built, measuring light pre-exposed by this.
    Reserved(f32),
    /// The graph ran the pass that fills it.
    Measured(f32),
    /// Its copy for the CPU is recorded and about to be submitted.
    Copying(f32),
    /// Its copy for the CPU is in this submission.
    Copied(f32, SubmissionId),
}

impl LuminanceMeter {
    /// The latest luminance of the view that reached the CPU.
    pub fn latest(&self) -> Option<LuminanceHistogram> {
        self.latest_measured().map(|(_, histogram)| histogram)
    }

    /// [`Self::latest`] with the submission that copied it for the CPU, which
    /// orders the measurements of different views.
    pub fn latest_measured(&self) -> Option<(SubmissionId, LuminanceHistogram)> {
        self.ring().latest.clone()
    }

    /// Require a measurement made after the view changed. Older readbacks
    /// still feed exposure adaptation, but cannot end continuation frames.
    pub(super) fn expect_new_measurement(&self) {
        let mut ring = self.ring();
        ring.fresh_after = ring
            .last_submitted
            .max(ring.latest.as_ref().map(|(at, _)| *at));
    }

    pub(super) fn latest_current(&self) -> Option<LuminanceHistogram> {
        let ring = self.ring();
        let (at, histogram) = ring.latest.as_ref()?;
        ring.fresh_after
            .is_none_or(|before| *at > before)
            .then(|| histogram.clone())
    }

    fn ring(&self) -> std::sync::MutexGuard<'_, Ring> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Take a histogram buffer for this frame to measure light pre-exposed by
    /// `pre_exposure` into, with the index [`Self::measured`] takes. `None`
    /// while every buffer is still on its way to the CPU.
    pub(super) fn reserve(
        &self,
        gpu: &GpuDevice,
        pre_exposure: f32,
    ) -> Result<Option<(usize, Buffer)>, GpuError> {
        let mut ring = self.ring();
        let index = match ring.slots.iter().position(|slot| slot.stage == Stage::Free) {
            Some(index) => index,
            None if ring.slots.len() < LUMINANCE_READBACK_FRAMES => {
                ring.slots.push(Slot::new(gpu)?);
                ring.slots.len() - 1
            }
            None => return Ok(None),
        };
        let slot = &mut ring.slots[index];
        slot.stage = Stage::Reserved(pre_exposure);
        Ok(Some((index, slot.histogram.clone())))
    }

    /// The pass measuring into the buffer `index` ran.
    pub(super) fn measured(&self, index: usize) {
        if let Some(slot) = self.ring().slots.get_mut(index) {
            if let Stage::Reserved(pre_exposure) = slot.stage {
                slot.stage = Stage::Measured(pre_exposure);
            }
        }
    }

    /// Record the copy of each histogram measured this frame for the CPU, and
    /// free the buffers no pass measured into. Whether it recorded a copy.
    pub(super) fn record_copies(&self, encoder: &mut CommandEncoder) -> bool {
        let mut recorded = false;
        for slot in &mut self.ring().slots {
            match slot.stage {
                Stage::Reserved(_) => slot.stage = Stage::Free,
                Stage::Measured(pre_exposure) => {
                    encoder.copy_buffer_to_buffer(
                        &slot.histogram,
                        0,
                        &slot.readback,
                        0,
                        HISTOGRAM_BYTES,
                    );
                    slot.stage = Stage::Copying(pre_exposure);
                    recorded = true;
                }
                _ => {}
            }
        }
        recorded
    }

    /// The copies [`Self::record_copies`] recorded went in `submission`, or
    /// nowhere when it is `None`.
    pub(super) fn submitted(&self, submission: Option<SubmissionId>) {
        let mut ring = self.ring();
        let copied = ring
            .slots
            .iter()
            .any(|slot| matches!(slot.stage, Stage::Copying(_)));
        if copied {
            ring.last_submitted = ring.last_submitted.max(submission);
        }
        for slot in &mut ring.slots {
            if let Stage::Copying(pre_exposure) = slot.stage {
                slot.stage = match submission {
                    Some(submission) => Stage::Copied(pre_exposure, submission),
                    None => Stage::Free,
                };
            }
        }
    }

    /// Read each histogram whose copy is in a submission up to `completed`,
    /// keeping the newest as the latest, and free its buffers. Never waits:
    /// a mapping that does not finish at once is tried again next frame.
    pub(super) fn read_completed(
        &self,
        gpu: &GpuDevice,
        completed: Option<SubmissionId>,
    ) -> Result<(), GpuError> {
        let Some(completed) = completed else {
            return Ok(());
        };
        let mut ring = self.ring();
        let Ring { slots, latest, .. } = &mut *ring;
        for slot in slots {
            let Stage::Copied(pre_exposure, submission) = slot.stage else {
                continue;
            };
            if submission > completed {
                continue;
            }
            let mut histogram = None;
            let mapping = gpu.map_buffer(&slot.readback, 0..HISTOGRAM_BYTES, Some(submission), {
                let histogram = &mut histogram;
                move |bytes| *histogram = LuminanceHistogram::from_bytes(bytes, pre_exposure)
            });
            let Some(result) = poll_once(mapping) else {
                continue;
            };
            slot.stage = Stage::Free;
            result?;
            let newer = latest.as_ref().is_none_or(|(at, _)| submission > *at);
            if let (true, Some(histogram)) = (newer, histogram) {
                *latest = Some((submission, histogram));
            }
        }
        Ok(())
    }
}

impl Slot {
    fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        Ok(Self {
            histogram: gpu.create_buffer(&BufferDescriptor {
                label: Some("luminance_histogram"),
                size: HISTOGRAM_BYTES,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            })?,
            readback: gpu.create_buffer(&BufferDescriptor {
                label: Some("luminance_histogram_readback"),
                size: HISTOGRAM_BYTES,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            })?,
            stage: Stage::Free,
        })
    }
}

/// Run `future` as far as it goes without waiting. A native mapping after its
/// submission completed finishes at once; one that is still pending is
/// dropped, which unmaps its buffer.
fn poll_once<T>(future: impl Future<Output = T>) -> Option<T> {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delayed_old_histogram_cannot_finish_a_changed_views_convergence() {
        let meter = LuminanceMeter::default();
        let histogram = LuminanceHistogram {
            bins: [1; 256],
            pre_exposure: 1.0,
        };
        let at = |value| SubmissionId::new(value).unwrap();
        // The CPU sees submission 1 while two older-view measurements are
        // still in flight. A changed view needs a later measurement.
        {
            let mut ring = meter.ring();
            ring.latest = Some((at(1), histogram.clone()));
            ring.last_submitted = Some(at(3));
        }
        assert!(meter.latest_current().is_some());
        meter.expect_new_measurement();
        for submission in 1..=3 {
            meter.ring().latest = Some((at(submission), histogram.clone()));
            assert!(
                meter.latest_current().is_none(),
                "old measurement {submission}"
            );
            assert!(
                meter.latest().is_some(),
                "adaptation still has a measurement"
            );
        }
        meter.ring().latest = Some((at(4), histogram));
        assert!(
            meter.latest_current().is_some(),
            "the new view has reached the CPU"
        );
    }
}
