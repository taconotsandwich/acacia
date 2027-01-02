//! Fixed analysis text work over the largest spectrum inspection.

use std::{hint::black_box, sync::Arc, time::Instant};

use acacia_audio::{
    AudioBusId, AudioLiveEdit, AudioLiveEditResult, BusAnalysisInspection, LoudnessInspection, MAX_SPECTRUM_BANDS,
    MixInspection, SpectrumInspection,
};

use crate::live::views::{
    LiveSource, LiveSourceError,
    analysis::{AnalysisText, AnalysisView, GRAPH_COLUMNS, MAX_ROWS},
};
use acacia_audio_session_editor::live::{LiveCommandState, LiveObservation, LiveStatus};

use super::live_profiler::empty_inspection;

pub const DRAWS: usize = 1000;
const RATE: u32 = 48_000;

/// The most a reading can hold.
pub fn longest_reading() -> SpectrumInspection {
    SpectrumInspection {
        bands: (0..MAX_SPECTRUM_BANDS)
            .map(|band| (band % 7) as f32 / 7.0 + 0.01)
            .collect(),
        first_bin: 0,
        bins_per_band: 16,
        sample_rate: RATE,
        window_size: 16_384,
        rms: 0.5,
        dsp_sample: 0,
        sequence: 1,
    }
}

pub struct AnalysisWorkload {
    view: AnalysisView<u64>,
    now: Instant,
}

impl AnalysisWorkload {
    pub fn fixture() -> Self {
        let now = Instant::now();
        let mut snapshot = empty_inspection();
        let mut source = ReadingSource {
            observation: Arc::new(LiveObservation {
                sequence: 1,
                runtime: 1,
                received_at: now,
                snapshot: Box::new(snapshot.clone()),
            }),
            commands: 0,
        };
        let mut view = AnalysisView::default();
        view.update(&mut source, now);
        view.analyze_bus(&mut source);
        snapshot.mix = Some(MixInspection {
            voices: Vec::new(),
            analysis: vec![BusAnalysisInspection {
                bus: AudioBusId::MASTER,
                loudness_running: true,
                spectrum_running: true,
                loudness: Some(LoudnessInspection {
                    momentary_lufs: Some(-20.0),
                    short_term_lufs: None,
                    integrated_lufs: None,
                    max_momentary_lufs: Some(-20.0),
                    max_short_term_lufs: None,
                    true_peak_dbtp: None,
                    loudness_range_lu: 0.0,
                    percentile_10_lufs: None,
                    percentile_95_lufs: None,
                    sample_rate: RATE,
                    dsp_sample: 0,
                    sequence: 1,
                }),
                spectrum: Some(longest_reading()),
            }],
            hdr: Vec::new(),
        });
        source.observation = Arc::new(LiveObservation {
            sequence: 2,
            runtime: 1,
            received_at: now,
            snapshot: Box::new(snapshot),
        });
        view.update(&mut source, now);
        Self { view, now }
    }

    pub fn draw(&self) -> AnalysisText {
        let mut text = AnalysisText::default();
        for _ in 0..DRAWS {
            text = black_box(self.view.text(self.now));
        }
        text
    }
}

pub fn text_bytes(text: &AnalysisText) -> usize {
    [
        &text.status,
        &text.buses,
        &text.levels,
        &text.loudness,
        &text.spectrum,
        &text.graph,
    ]
    .iter()
    .map(|part| part.len())
    .sum()
}

pub fn check() {
    let text = AnalysisWorkload::fixture().draw();
    assert!(text.status.contains("Reading Master."), "{text:?}");
    assert!(text.loudness.contains("Momentary -20.0"), "{text:?}");
    assert!(text.spectrum.contains("Strongest"), "{text:?}");
    assert!(text.spectrum.lines().count() <= MAX_ROWS + 1);
    assert!(text.graph.starts_with("M "));
    assert!(text.graph.matches(['M', 'L']).count() <= GRAPH_COLUMNS);
    assert!(text_bytes(&text) > 0);
}

struct ReadingSource {
    observation: Arc<LiveObservation>,
    commands: u64,
}

impl LiveSource for ReadingSource {
    type CommandId = u64;

    fn status(&self) -> Option<LiveStatus> {
        Some(LiveStatus::Connected { runtime: 1 })
    }

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        Some(self.observation.clone())
    }

    fn send(&mut self, _: AudioLiveEdit) -> Result<Self::CommandId, LiveSourceError> {
        self.commands += 1;
        Ok(self.commands)
    }

    fn command(&self, _: Self::CommandId) -> Option<LiveCommandState> {
        Some(LiveCommandState::Observed {
            result: AudioLiveEditResult::Accepted,
            sequence: 2,
        })
    }
}
