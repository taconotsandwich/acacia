use acacia_audio_clock::BeatClock;
use acacia_audio_device::state::mix::AudioStateInternal as _;
use acacia_audio_mixer::BusHdrInspection;
use serde::{Deserialize, Serialize};

use crate::AudioEvents;
use acacia_audio_core::{BusId, VoiceId};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::analysis::LoudnessSnapshot;
use acacia_audio_mixer::voice::monitor::VoiceContribution;
use acacia_audio_spatial::spatial::paths::VoicePath;

/// The most bands a [`SpectrumInspection`] carries, so that a bus's reading
/// stays small however long its window is.
pub const MAX_SPECTRUM_BANDS: usize = 512;

/// Present while a voice is putting sound into the mix, a bus runs an analyzer,
/// or a bus has an HDR window.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixInspection {
    pub voices: Vec<VoiceContributionInspection>,
    /// Every bus with an analyzer running.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub analysis: Vec<BusAnalysisInspection>,
    /// Every bus with an HDR window.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hdr: Vec<BusHdrInspection>,
}

/// What a bus's analyzers read last. A running analyzer with no reading has
/// not finished its first measurement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BusAnalysisInspection {
    pub bus: BusId,
    pub loudness_running: bool,
    pub spectrum_running: bool,
    pub loudness: Option<LoudnessInspection>,
    pub spectrum: Option<SpectrumInspection>,
}

/// A [`LoudnessSnapshot`] that JSON can hold: `None`, null on the wire, where
/// the snapshot reads minus infinity because nothing loud enough was heard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoudnessInspection {
    pub momentary_lufs: Option<f32>,
    pub short_term_lufs: Option<f32>,
    pub integrated_lufs: Option<f32>,
    pub max_momentary_lufs: Option<f32>,
    pub max_short_term_lufs: Option<f32>,
    pub true_peak_dbtp: Option<f32>,
    pub loudness_range_lu: f32,
    pub percentile_10_lufs: Option<f32>,
    pub percentile_95_lufs: Option<f32>,
    pub sample_rate: u32,
    pub dsp_sample: u64,
    pub sequence: u64,
}

impl From<LoudnessSnapshot> for LoudnessInspection {
    fn from(snapshot: LoudnessSnapshot) -> Self {
        let measured = |value: f32| value.is_finite().then_some(value);
        Self {
            momentary_lufs: measured(snapshot.momentary_lufs),
            short_term_lufs: measured(snapshot.short_term_lufs),
            integrated_lufs: measured(snapshot.integrated_lufs),
            max_momentary_lufs: measured(snapshot.max_momentary_lufs),
            max_short_term_lufs: measured(snapshot.max_short_term_lufs),
            true_peak_dbtp: measured(snapshot.true_peak_dbtp),
            loudness_range_lu: snapshot.loudness_range_lu,
            percentile_10_lufs: measured(snapshot.percentile_10_lufs),
            percentile_95_lufs: measured(snapshot.percentile_95_lufs),
            sample_rate: snapshot.sample_rate,
            dsp_sample: snapshot.dsp_sample,
            sequence: snapshot.sequence,
        }
    }
}

/// A spectrum reading gathered into at most [`MAX_SPECTRUM_BANDS`] bands, each
/// holding the strongest of its bins.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SpectrumInspection {
    /// Linear magnitudes, lowest band first. A full-scale sine centered on a
    /// bin reads 1.0 in the band that holds it.
    pub bands: Vec<f32>,
    /// The transform bin the first band starts on.
    pub first_bin: u32,
    pub bins_per_band: u32,
    pub sample_rate: u32,
    pub window_size: u32,
    /// The RMS level of the analyzed window, before the taper.
    pub rms: f32,
    pub dsp_sample: u64,
    pub sequence: u64,
}

impl SpectrumInspection {
    /// The centers of a band's first and last bins, in Hz.
    pub fn band_hz(&self, band: usize) -> [f32; 2] {
        let hz = |bin: usize| bin as f32 * self.sample_rate as f32 / self.window_size.max(1) as f32;
        let bins = self.bins_per_band as usize;
        let first = self.first_bin as usize + band * bins;
        [hz(first), hz(first + bins.max(1) - 1)]
    }

    /// The strongest band and its magnitude.
    pub fn strongest(&self) -> Option<(usize, f32)> {
        self.bands
            .iter()
            .copied()
            .enumerate()
            .max_by(|(_, low), (_, high)| low.total_cmp(high))
    }
}

#[cfg(feature = "analysis")]
impl From<&acacia_audio_mixer::analysis::SpectrumSnapshot> for SpectrumInspection {
    fn from(snapshot: &acacia_audio_mixer::analysis::SpectrumSnapshot) -> Self {
        let bins = snapshot
            .magnitudes
            .len()
            .div_ceil(MAX_SPECTRUM_BANDS)
            .max(1);
        Self {
            bands: snapshot
                .magnitudes
                .chunks(bins)
                .map(|band| {
                    band.iter()
                        .copied()
                        .filter(|magnitude| magnitude.is_finite())
                        .fold(0.0, f32::max)
                })
                .collect(),
            first_bin: snapshot.first_bin as u32,
            bins_per_band: bins as u32,
            sample_rate: snapshot.sample_rate,
            window_size: snapshot.window_size as u32,
            rms: if snapshot.rms.is_finite() {
                snapshot.rms
            } else {
                0.0
            },
            dsp_sample: snapshot.dsp_sample,
            sequence: snapshot.sequence,
        }
    }
}

/// One voice's last block as it left for its routes: after its gains and any
/// HDR window, before bus gains, mute, solo and send levels. A voice that is
/// virtual or paused reads zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceContributionInspection {
    pub voice: VoiceId,
    /// The block's energy after the voice's gains over its energy before them,
    /// as an amplitude, so it includes the pan law.
    pub rendered_gain: f32,
    pub bus: BusId,
    /// The bus names from the one the voice renders into up to Master.
    pub bus_path: Vec<String>,
    /// The loudest sample of any channel, falling 12 dB per second like a bus
    /// meter.
    pub peak: f32,
    /// Every channel's samples over the last block.
    pub rms: f32,
    /// The room routes the voice is heard along, one for each listener that has
    /// one. A voice without routes is heard straight from its source.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<VoicePathInspection>,
}

/// The room route to one listener.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VoicePathInspection {
    pub listener: u8,
    pub path: VoicePath,
}

pub(super) fn capture(
    audio: &AudioState,
    mixer: &AudioMixer,
    _events: Option<&AudioEvents>,
    _beat: Option<&BeatClock>,
) -> Option<MixInspection> {
    let contributions = audio.voice_contributions();
    let analysis = bus_analysis(mixer);
    let hdr: Vec<_> = mixer
        .buses()
        .iter()
        .filter_map(|info| mixer.bus_hdr(info.id))
        .collect();
    let sounding = contributions
        .iter()
        .any(|(_, _, contribution)| *contribution != VoiceContribution::default());
    (sounding || !analysis.is_empty() || !hdr.is_empty()).then(|| MixInspection {
        voices: contributions
            .iter()
            .map(|(voice, bus, contribution)| VoiceContributionInspection {
                voice: *voice,
                rendered_gain: contribution.rendered_gain,
                bus: *bus,
                bus_path: bus_path(mixer, *bus),
                peak: contribution.peak,
                rms: contribution.rms,
                paths: voice_paths(audio, *voice),
            })
            .collect(),
        analysis,
        hdr,
    })
}

fn voice_paths(audio: &AudioState, voice: VoiceId) -> Vec<VoicePathInspection> {
    let paths = audio.voice_paths(voice).0;
    (0u8..)
        .zip(paths)
        .filter_map(|(listener, path)| {
            Some(VoicePathInspection {
                listener,
                path: path?,
            })
        })
        .collect()
}

fn bus_analysis(mixer: &AudioMixer) -> Vec<BusAnalysisInspection> {
    mixer
        .buses()
        .iter()
        .filter_map(|info| {
            let loudness_running = mixer.loudness_running(info.id);
            let spectrum_running = spectrum_running(mixer, info.id);
            (loudness_running || spectrum_running).then(|| BusAnalysisInspection {
                bus: info.id,
                loudness_running,
                spectrum_running,
                loudness: mixer.loudness(info.id).map(Into::into),
                spectrum: spectrum_reading(mixer, info.id),
            })
        })
        .collect()
}

#[cfg(feature = "analysis")]
fn spectrum_running(mixer: &AudioMixer, bus: BusId) -> bool {
    mixer.spectrum_running(bus)
}

#[cfg(not(feature = "analysis"))]
fn spectrum_running(_mixer: &AudioMixer, _bus: BusId) -> bool {
    false
}

#[cfg(feature = "analysis")]
fn spectrum_reading(mixer: &AudioMixer, bus: BusId) -> Option<SpectrumInspection> {
    mixer.spectrum(bus).as_ref().map(Into::into)
}

#[cfg(not(feature = "analysis"))]
fn spectrum_reading(_mixer: &AudioMixer, _bus: BusId) -> Option<SpectrumInspection> {
    None
}

/// The render pass sends a voice on an unknown bus to Master, so this does too.
fn bus_path(mixer: &AudioMixer, bus: BusId) -> Vec<String> {
    let mut path = Vec::new();
    let mut next = mixer.bus(bus).or_else(|| mixer.bus(BusId(0)));
    while let Some(bus) = next {
        path.push(bus.path.clone());
        next = bus.parent.and_then(|parent| mixer.bus(parent));
    }
    path
}

#[cfg(test)]
#[path = "../tests/mixer/voice_contribution.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../tests/mixer/bus_analysis.rs"]
pub(crate) mod bus_analysis_tests;

#[cfg(test)]
#[path = "../tests/mixer/voice_graph.rs"]
pub(crate) mod voice_graph_tests;
