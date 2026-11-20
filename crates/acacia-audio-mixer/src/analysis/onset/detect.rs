use super::{OnsetEvent, OnsetOptions, OnsetShared, OnsetSnapshot};
use std::sync::Arc;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;

pub(super) use snapshot::State;

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct Candidate {
    flux: f32,
    threshold: f32,
    rms: f32,
    center: u64,
    energy_rising: bool,
}
test_access! {

pub(super) struct Detector {
    pub(super) recording: crate::command_capture::AnalyzerRecording,
    previous: Box<[f32]>,
    history: Box<[f32]>,
    history_head: usize,
    held: usize,
    sensitivity: f32,
    silence: f32,
    min_interval: u64,
    window_half: u64,
    sample_rate: u32,
    start: u64,
    previous_flux: f32,
    candidate: Option<Candidate>,
    last_onset: Option<u64>,
    count: u64,
    dropped: u64,
    events: crossbeam_channel::Sender<OnsetEvent>,
    shared: Arc<OnsetShared>,
}
}

impl Detector {
    pub(super) fn new(
        options: &OnsetOptions,
        sample_rate: u32,
        history: usize,
        events: crossbeam_channel::Sender<OnsetEvent>,
        shared: Arc<OnsetShared>,
    ) -> Self {
        Self {
            recording: crate::command_capture::AnalyzerRecording::new(
                crate::command_capture::RecordedAnalyzerDefinition::Onset {
                    options: options.clone(),
                    sample_rate,
                },
            ),
            previous: vec![0.0; options.window_size / 2 + 1].into_boxed_slice(),
            history: vec![0.0; history].into_boxed_slice(),
            history_head: 0,
            held: 0,
            sensitivity: options.sensitivity,
            silence: 10.0_f32.powf(options.silence_db / 20.0),
            min_interval: (f64::from(options.min_interval_ms) * f64::from(sample_rate) / 1000.0)
                .ceil() as u64,
            window_half: options.window_size as u64 / 2,
            sample_rate,
            start: 0,
            previous_flux: 0.0,
            candidate: None,
            last_onset: None,
            count: 0,
            dropped: 0,
            events,
            shared,
        }
    }

    pub(super) fn set_start(&mut self, start: u64) {
        self.start = start;
    }
    test_access! {

        pub(super) fn push(&mut self, magnitudes: &[f32], rms: f32, end: u64) {
            let mut flux = 0.0_f64;
            for (current, previous) in magnitudes.iter().zip(&mut self.previous).skip(1) {
                let current = if current.is_finite() { *current } else { 0.0 };
                flux += f64::from((current - *previous).max(0.0));
                *previous = current;
            }
            let flux = (flux / (magnitudes.len() - 1) as f64) as f32;
            let mean = self.history[..self.held]
                .iter()
                .map(|v| f64::from(*v))
                .sum::<f64>()
                / self.held.max(1) as f64;
            let variance = self.history[..self.held]
                .iter()
                .map(|v| (f64::from(*v) - mean).powi(2))
                .sum::<f64>()
                / self.held.max(1) as f64;
            let threshold = (mean + f64::from(self.sensitivity) * variance.sqrt()).max(1e-6) as f32;
            self.pick(flux);
            self.candidate = Some(Candidate {
                flux,
                threshold,
                rms,
                center: end.saturating_sub(self.window_half).max(self.start),
                // A note ending spreads energy into side bins too. Reject a
                // declining RMS window; 1% tolerance permits cycle-to-cycle
                // variation and equal-energy timbre changes.
                energy_rising: self
                    .candidate
                    .is_none_or(|previous| rms >= previous.rms * 0.99),
            });
            self.history[self.history_head] = flux;
            self.history_head = (self.history_head + 1) % self.history.len();
            self.held = (self.held + 1).min(self.history.len());
            self.shared.publish(OnsetSnapshot {
                flux,
                threshold,
                rms,
                sample_rate: self.sample_rate,
                dsp_sample: end,
                onset_count: self.count,
                last_onset_sample: self.last_onset.unwrap_or(0),
                dropped_events: self.dropped,
                ..Default::default()
            });
        }
    }

    fn pick(&mut self, flux: f32) {
        if let Some(candidate) = self.candidate {
            let ready = self
                .last_onset
                .is_none_or(|last| candidate.center.saturating_sub(last) >= self.min_interval);
            if ready
                && candidate.rms >= self.silence
                && candidate.energy_rising
                && candidate.flux > candidate.threshold
                && candidate.flux > self.previous_flux
                && candidate.flux >= flux
            {
                self.count = self.count.saturating_add(1);
                self.last_onset = Some(candidate.center);
                let event = OnsetEvent {
                    dsp_sample: candidate.center,
                    strength: candidate.flux,
                    sample_rate: self.sample_rate,
                };
                let events = &self.events;
                if !self
                    .recording
                    .onset(event, || events.try_send(event).is_ok())
                {
                    self.dropped = self.dropped.saturating_add(1);
                }
            }
            self.previous_flux = candidate.flux;
        }
    }

    pub(super) fn finish(&mut self) {
        self.pick(0.0);
        self.candidate = None;
        if let Some(mut snapshot) = self.shared.read() {
            snapshot.onset_count = self.count;
            snapshot.last_onset_sample = self.last_onset.unwrap_or(0);
            snapshot.dropped_events = self.dropped;
            self.shared.publish(snapshot);
        }
    }
    test_access! {

        pub(super) fn reset(&mut self, dsp_sample: u64) {
            self.previous.fill(0.0);
            self.history.fill(0.0);
            self.history_head = 0;
            self.held = 0;
            self.previous_flux = 0.0;
            self.candidate = None;
            self.last_onset = None;
            self.count = 0;
            self.dropped = 0;
            self.shared.clear_events();
            self.shared.publish(OnsetSnapshot {
                sample_rate: self.sample_rate,
                dsp_sample,
                ..Default::default()
            });
        }
    }
}
