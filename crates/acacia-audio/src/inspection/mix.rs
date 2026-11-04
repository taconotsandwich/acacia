use serde::{Deserialize, Serialize};

use crate::voice::monitor::VoiceContribution;
use crate::{AudioEvents, AudioMixer, AudioState, BeatClock, BusId, VoiceId};

/// Present while at least one voice is putting sound into the mix.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixInspection {
    pub voices: Vec<VoiceContributionInspection>,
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
}

pub(super) fn capture(
    audio: &AudioState,
    mixer: &AudioMixer,
    _events: Option<&AudioEvents>,
    _beat: Option<&BeatClock>,
) -> Option<MixInspection> {
    let contributions = audio.voice_contributions();
    contributions
        .iter()
        .any(|(_, _, contribution)| *contribution != VoiceContribution::default())
        .then(|| MixInspection {
            voices: contributions
                .iter()
                .map(|(voice, bus, contribution)| VoiceContributionInspection {
                    voice: *voice,
                    rendered_gain: contribution.rendered_gain,
                    bus: *bus,
                    bus_path: bus_path(mixer, *bus),
                    peak: contribution.peak,
                    rms: contribution.rms,
                })
                .collect(),
        })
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
mod tests;
