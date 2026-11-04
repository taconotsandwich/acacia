use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

pub(crate) mod delivery;
mod timeline;
pub(crate) use timeline::MarkerWriter;
use timeline::PlaybackTimeline;
pub(crate) use timeline::RenderProgress;
pub use timeline::VoiceMarker;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum PlaybackState {
    Pending,
    Scheduled,
    Playing,
    Paused,
    Stopping,
    Finished,
    Stopped,
    Rejected,
    Evicted,
    Virtualized,
}

impl PlaybackState {
    pub(crate) fn from_code(code: u8) -> Self {
        match code {
            0 => Self::Pending,
            1 => Self::Scheduled,
            2 => Self::Playing,
            3 => Self::Paused,
            4 => Self::Stopping,
            5 => Self::Finished,
            6 => Self::Stopped,
            7 => Self::Rejected,
            9 => Self::Virtualized,
            _ => Self::Evicted,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Finished | Self::Stopped | Self::Rejected | Self::Evicted
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VoiceStatus {
    pub state: PlaybackState,
    pub dsp_sample: u64,
}

#[derive(Clone)]
pub struct VoiceMonitor(Arc<MonitorData>, Option<Arc<delivery::DeliveryRoute>>);

struct MonitorData {
    status: AtomicU64,
    preset_ready: AtomicBool,
    rewind_requested: AtomicBool,
    timeline: PlaybackTimeline,
    effect_meters: [crate::mixer::effect_meter::EffectMeter; crate::dsp::chain::MAX_EFFECTS],
    delivery_storage: Arc<crate::memory::MemoryReservation>,
    _storage: crate::memory::MemoryReservation,
}

impl Default for VoiceMonitor {
    fn default() -> Self {
        Self::new(&[], 48_000, 0.0, 0.0, &crate::AudioMemory::default())
            .expect("unlimited standalone voice monitor")
    }
}

impl std::fmt::Debug for VoiceMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.read().fmt(f)
    }
}

impl PartialEq for VoiceMonitor {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl VoiceMonitor {
    pub(crate) fn new(
        markers: &[f32],
        rate: u32,
        start: f64,
        offset: f64,
        memory: &crate::AudioMemory,
    ) -> Result<Self, crate::AudioError> {
        Self::from_frames(
            markers.iter().enumerate().map(|(index, position)| {
                (
                    (f64::from(*position) * f64::from(rate)).round(),
                    index as u32,
                )
            }),
            rate,
            start,
            offset,
            memory,
        )
    }

    pub(crate) fn from_cues(
        cues: &[crate::AudioCue],
        rate: u32,
        start: f64,
        offset: f64,
        memory: &crate::AudioMemory,
    ) -> Result<Self, crate::AudioError> {
        Self::from_frames(
            cues.iter()
                .enumerate()
                .map(|(index, cue)| (cue.frame as f64, index as u32)),
            rate,
            start,
            offset,
            memory,
        )
    }

    fn from_frames(
        positions: impl ExactSizeIterator<Item = (f64, u32)>,
        rate: u32,
        start: f64,
        offset: f64,
        memory: &crate::AudioMemory,
    ) -> Result<Self, crate::AudioError> {
        let storage = memory.reserve(
            crate::AudioMemoryCategory::Dsp,
            crate::memory::arc_storage_bytes::<MonitorData>() as u64,
        )?;
        let delivery_storage =
            memory.reserve(crate::AudioMemoryCategory::Dsp, delivery::storage_bytes())?;
        let timeline = PlaybackTimeline::from_frames(positions, rate, start, offset, memory)?;
        Ok(Self(
            Arc::new(MonitorData {
                status: AtomicU64::new(0),
                preset_ready: AtomicBool::new(true),
                rewind_requested: AtomicBool::new(false),
                effect_meters: std::array::from_fn(|_| Default::default()),
                timeline,
                delivery_storage: Arc::new(delivery_storage),
                _storage: storage,
            }),
            None,
        ))
    }

    pub(crate) fn effect_meters(
        &self,
    ) -> &[crate::mixer::effect_meter::EffectMeter; crate::dsp::chain::MAX_EFFECTS] {
        &self.0.effect_meters
    }

    pub(crate) fn set_preset_ready(&self, ready: bool) {
        self.0.preset_ready.store(ready, Ordering::Release);
    }

    pub(crate) fn preset_ready(&self) -> bool {
        self.0.preset_ready.load(Ordering::Acquire)
    }

    /// Ask the game side to reopen this voice's stream from its start.
    pub(crate) fn request_rewind(&self) {
        self.0.rewind_requested.store(true, Ordering::Release);
    }

    pub(crate) fn take_rewind(&self) -> bool {
        self.0.rewind_requested.load(Ordering::Relaxed)
            && self.0.rewind_requested.swap(false, Ordering::AcqRel)
    }

    pub fn position_seconds(&self) -> f64 {
        self.0.timeline.position()
    }
    pub fn played_seconds(&self) -> f64 {
        self.0.timeline.played()
    }
    pub fn sustaining(&self) -> bool {
        self.0.timeline.sustaining()
    }
    pub fn poll_marker(&self) -> Option<VoiceMarker> {
        self.0.timeline.poll_marker()
    }
    pub fn dropped_markers(&self) -> u64 {
        self.0.timeline.dropped()
    }

    pub(crate) fn take_marker_writer(&self) -> Option<MarkerWriter> {
        if self.1.is_some() {
            return None;
        }
        self.0.timeline.take_marker_writer()
    }

    pub(crate) fn rebase(&self, position: f64, offset: f64) {
        self.0.timeline.rebase(position, offset);
    }

    pub(crate) fn record_progress(
        &self,
        progress: RenderProgress,
        writer: Option<&mut MarkerWriter>,
    ) {
        if self.1.is_some() {
            self.defer_progress(progress);
            return;
        }
        self.0.timeline.record(progress, writer);
    }

    pub fn read(&self) -> VoiceStatus {
        let packed = self.0.status.load(Ordering::Acquire);
        let state = PlaybackState::from_code((packed & 15) as u8);
        VoiceStatus {
            state,
            dsp_sample: packed >> 4,
        }
    }

    pub(crate) fn update(&self, state: PlaybackState, sample: u64) {
        if self.defer_status(state, sample) {
            return;
        }
        let next = (sample.min(u64::MAX >> 4) << 4) | state as u64;
        let mut current = self.0.status.load(Ordering::Acquire);
        loop {
            let old_state = current & 15;
            if PlaybackState::from_code(old_state as u8).is_terminal() || old_state == state as u64
            {
                return;
            }
            match self
                .0
                .status
                .compare_exchange(current, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return,
                Err(observed) => current = observed,
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/voice/monitor.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/voice/monitor/storage.rs"]
mod storage_tests;
