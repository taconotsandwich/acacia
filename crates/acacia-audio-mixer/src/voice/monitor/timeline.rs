use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::resample::snap_source_frame as snap_frame;
use std::ops::Range;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
test_access! {

pub(crate) type MarkerWriter = Box<MarkerSender>;
}
test_access! {


#[derive(Debug)]
pub(crate) struct MarkerSender {
    producer: rtrb::Producer<VoiceMarker>,
    _ring: std::sync::Arc<acacia_audio_core::memory::MemoryReservation>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

impl std::ops::Deref for MarkerSender {
    type Target = rtrb::Producer<VoiceMarker>;
    fn deref(&self) -> &Self::Target {
        &self.producer
    }
}

impl std::ops::DerefMut for MarkerSender {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.producer
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceMarker {
    pub index: u32,
    pub dsp_sample: u64,
}
test_access! {

#[derive(Clone)]
pub(crate) struct RenderProgress {
    pub start: f64,
    pub end: f64,
    pub step: f64,
    pub frames: usize,
    pub dsp_sample: u64,
    pub loop_region: Option<Range<f64>>,
    pub looping: bool,
}
}

impl RenderProgress {
    pub(crate) fn slice(&self, start: u64, end: u64) -> Option<Self> {
        let first = start
            .saturating_sub(self.dsp_sample)
            .min(self.frames as u64) as usize;
        let last = end.saturating_sub(self.dsp_sample).min(self.frames as u64) as usize;
        if first >= last {
            return None;
        }
        let position = |frame: usize| {
            if frame == self.frames {
                return self.end;
            }
            let next = self.start + frame as f64 * self.step;
            if let Some(region) = self.loop_region.as_ref().filter(|_| self.looping)
                && next >= region.end
            {
                return region.start + (next - region.start) % (region.end - region.start);
            }
            if self.looping {
                next
            } else {
                next.min(self.end)
            }
        };
        Some(Self {
            start: position(first),
            end: position(last),
            frames: last - first,
            dsp_sample: self.dsp_sample.saturating_add(first as u64),
            ..self.clone()
        })
    }
}

struct Markers {
    positions: acacia_audio_core::memory::buffer::DspBuffer<(f64, u32)>,
    sample_rate: f64,
    writer: acacia_audio_clock::transport::Mailbox<MarkerSender>,
    receiver: Mutex<rtrb::Consumer<VoiceMarker>>,
    dropped: AtomicU64,
    started: AtomicBool,
    _ring: std::sync::Arc<acacia_audio_core::memory::MemoryReservation>,
}
test_access! {

pub(super) struct PlaybackTimeline {
    position: AtomicU64,
    played: AtomicU64,
    sustaining: AtomicBool,
    offset: AtomicU64,
    markers: Option<Markers>,
}
}

impl PlaybackTimeline {
    pub(super) fn from_frames(
        mut frames: impl ExactSizeIterator<Item = (f64, u32)>,
        rate: u32,
        start: f64,
        offset: f64,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let mut positions = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            frames.len(),
            memory,
            |_| Ok(frames.next().expect("counted marker position")),
        )?;
        let markers = if positions.is_empty() {
            None
        } else {
            positions.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let capacity = positions.len().saturating_mul(4).clamp(64, 4096);
            let ring_bytes = capacity * size_of::<VoiceMarker>()
                + acacia_audio_core::memory::arc_storage_bytes::<rtrb::RingBuffer<VoiceMarker>>()
                + acacia_audio_core::memory::arc_storage_bytes::<
                    acacia_audio_core::memory::MemoryReservation,
                >();
            let ring = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Dsp,
                ring_bytes as u64,
            )?;
            let storage = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Dsp,
                size_of::<MarkerSender>() as u64,
            )?;
            let ring = std::sync::Arc::new(ring);
            let (sender, receiver) = rtrb::RingBuffer::new(capacity);
            let writer = acacia_audio_clock::transport::Mailbox::default();
            writer.put(Box::new(MarkerSender {
                producer: sender,
                _ring: std::sync::Arc::clone(&ring),
                _storage: storage,
            }));
            Some(Markers {
                positions,
                sample_rate: f64::from(rate),
                writer,
                receiver: Mutex::new(receiver),
                dropped: AtomicU64::new(0),
                started: AtomicBool::new(false),
                _ring: ring,
            })
        };
        Ok(Self {
            position: AtomicU64::new(start.to_bits()),
            played: AtomicU64::new(0),
            sustaining: AtomicBool::new(false),
            offset: AtomicU64::new(offset.to_bits()),
            markers,
        })
    }

    fn offset(&self) -> f64 {
        f64::from_bits(self.offset.load(Ordering::Acquire))
    }

    pub(super) fn position(&self) -> f64 {
        f64::from_bits(self.position.load(Ordering::Acquire))
    }
    pub(super) fn played(&self) -> f64 {
        f64::from_bits(self.played.load(Ordering::Acquire))
    }
    pub(super) fn sustaining(&self) -> bool {
        self.sustaining.load(Ordering::Acquire)
    }
    pub(super) fn poll_marker(&self) -> Option<VoiceMarker> {
        self.markers.as_ref()?.receiver.try_lock().ok()?.pop().ok()
    }
    pub(super) fn take_marker_writer(&self) -> Option<MarkerWriter> {
        self.markers.as_ref()?.writer.take()
    }
    pub(super) fn dropped(&self) -> u64 {
        self.markers
            .as_ref()
            .map_or(0, |markers| markers.dropped.load(Ordering::Relaxed))
    }

    /// Report a jump to `position` (seconds into the source, which `offset`
    /// shifts to clip seconds) and let the next block fire a marker sitting
    /// exactly on it, as the first block does.
    pub(super) fn rebase(&self, position: f64, offset: f64) {
        self.offset.store(offset.to_bits(), Ordering::Release);
        self.position
            .store((position + offset).to_bits(), Ordering::Release);
        if let Some(markers) = &self.markers {
            markers.started.store(false, Ordering::Relaxed);
        }
    }

    pub(super) fn record(&self, progress: RenderProgress, writer: Option<&mut MarkerWriter>) {
        let advanced = if progress.looping {
            progress.frames as f64 * progress.step
        } else {
            (progress.end - progress.start).max(0.0)
        };
        self.position
            .store((progress.end + self.offset()).to_bits(), Ordering::Release);
        self.played
            .store((self.played() + advanced).to_bits(), Ordering::Release);
        self.sustaining.store(
            progress.looping
                && progress
                    .loop_region
                    .as_ref()
                    .is_some_and(|region| progress.start + advanced >= region.start),
            Ordering::Release,
        );
        self.record_markers(progress, writer);
    }

    pub(super) fn record_markers(
        &self,
        progress: RenderProgress,
        writer: Option<&mut MarkerWriter>,
    ) {
        let advanced = if progress.looping {
            progress.frames as f64 * progress.step
        } else {
            (progress.end - progress.start).max(0.0)
        };
        let Some(markers) = &self.markers else {
            return;
        };
        let Some(writer) = writer else {
            return;
        };
        if progress.frames == 0 || advanced <= 0.0 {
            return;
        }
        let mut start = snap_frame((progress.start + self.offset()) * markers.sample_rate);
        let mut remaining = snap_frame(advanced * markers.sample_rate);
        let mut traversed = 0.0;
        let step = progress.step * markers.sample_rate;
        let region = progress
            .loop_region
            .filter(|_| progress.looping)
            .map(|region| {
                snap_frame(region.start * markers.sample_rate)
                    ..snap_frame(region.end * markers.sample_rate)
            });
        let mut include_start = !markers.started.swap(true, Ordering::Relaxed);
        loop {
            if writer.is_full() {
                markers.dropped.fetch_add(
                    markers.count_remaining(start, remaining, include_start, region.as_ref()),
                    Ordering::Relaxed,
                );
                return;
            }
            let length = region.as_ref().map_or(remaining, |region| {
                remaining.min((region.end - start).max(0.0))
            });
            let end = snap_frame(start + length);
            let wraps = region.as_ref().is_some_and(|region| end >= region.end);
            let first = markers.positions.partition_point(|(position, _)| {
                *position < start || (!include_start && *position == start)
            });
            for &(position, index) in &markers.positions[first..] {
                if position > end || (wraps && position == end) {
                    break;
                }
                let frame = ((traversed + position - start) / step - 1e-7)
                    .ceil()
                    .max(0.0) as usize;
                if frame > progress.frames {
                    continue;
                }
                if writer
                    .push(VoiceMarker {
                        index,
                        dsp_sample: progress.dsp_sample.saturating_add(frame as u64),
                    })
                    .is_err()
                {
                    markers.dropped.fetch_add(1, Ordering::Relaxed);
                }
            }
            remaining = snap_frame((remaining - length).max(0.0));
            traversed += length;
            let Some(region) = &region else {
                break;
            };
            if !wraps || region.start >= region.end {
                break;
            }
            start = region.start;
            include_start = true;
        }
    }
}

impl Markers {
    fn count_range(&self, start: f64, end: f64, include_start: bool, include_end: bool) -> u64 {
        let first = self.positions.partition_point(|(position, _)| {
            *position < start || (!include_start && *position == start)
        });
        let last = self
            .positions
            .partition_point(|(position, _)| *position < end || (include_end && *position == end));
        last.saturating_sub(first) as u64
    }

    fn count_remaining(
        &self,
        start: f64,
        advanced: f64,
        include_start: bool,
        region: Option<&Range<f64>>,
    ) -> u64 {
        let Some(region) = region else {
            return self.count_range(start, start + advanced, include_start, true);
        };
        let distance = (region.end - start).max(0.0);
        if advanced < distance {
            return self.count_range(start, start + advanced, include_start, true);
        }
        let mut count = self.count_range(start, region.end, include_start, false);
        let remaining = advanced - distance;
        let length = region.end - region.start;
        let loops = (remaining / length).floor() as u64;
        count = count.saturating_add(self.count_range(region.start, region.start, true, true));
        count = count.saturating_add(loops.saturating_mul(self.count_range(
            region.start,
            region.end,
            true,
            false,
        )));
        count.saturating_add(self.count_range(
            region.start,
            region.start + remaining % length,
            false,
            true,
        ))
    }
}

#[cfg(test)]
#[path = "../../tests/voice/monitor/timeline/mod.rs"]
mod tests;
