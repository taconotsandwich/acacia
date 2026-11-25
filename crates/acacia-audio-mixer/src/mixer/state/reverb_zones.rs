use super::{ActiveVoice, MixerEngine, RenderScratch};
use acacia_audio_clock::FadeInternal;
use acacia_audio_spatial::reverb_zone::runtime::ZoneMix;

use acacia_audio_capture_api::FadeState;

use acacia_audio_clock::Fade;
use acacia_audio_clock::FadeShape;
use acacia_audio_clock::SendTap;
use acacia_audio_spatial::ListenerSet;
use acacia_audio_spatial::MAX_REVERB_BUSES;
use acacia_audio_spatial::PreparedReverbZonesInternal;
use acacia_audio_voice::voice::routing::MAX_VOICE_SENDS;
use acacia_audio_voice::voice::routing::VoiceSend;
test_access! {

pub(crate) const MAX_ROUTE_SENDS: usize = MAX_VOICE_SENDS + MAX_REVERB_BUSES;
}

test_access! {

#[derive(Debug)]
pub(crate) struct ReverbSends {
    pub level: f32,
#[cfg(feature="test-support")]
    pub sends: [Option<VoiceSend>; MAX_REVERB_BUSES],
#[cfg(not(feature="test-support"))]
    pub(crate) sends: [Option<VoiceSend>; MAX_REVERB_BUSES],
#[cfg(feature="test-support")]
    pub fades: [FadeState; MAX_REVERB_BUSES],
#[cfg(not(feature="test-support"))]
    pub(crate) fades: [FadeState; MAX_REVERB_BUSES],
}
}

impl Default for ReverbSends {
    fn default() -> Self {
        Self {
            level: 1.0,
            sends: [None; MAX_REVERB_BUSES],
            fades: std::array::from_fn(|_| FadeState::new_instant(0.0)),
        }
    }
}

impl MixerEngine {
    pub(super) fn prepare_reverb_zones(&mut self, sample_rate: u32) {
        if self
            .reverb_zones
            .recorded()
            .buses
            .iter()
            .all(Option::is_none)
        {
            return;
        }
        let mix = self.reverb_zones.mix(&self.listeners);
        for voice in self.active_voices.slots_mut().iter_mut().flatten() {
            voice.prepare_reverb(&mix, &self.listeners, sample_rate);
        }
    }
}

impl ActiveVoice {
    fn prepare_reverb(&mut self, mix: &ZoneMix, listeners: &ListenerSet, sample_rate: u32) {
        let mut levels = [0.0f64; MAX_REVERB_BUSES];
        if self.spatial.is_some() || self.ambisonic.is_some() {
            let position = self
                .spatial
                .as_ref()
                .map_or(glam::Vec3::ZERO, |value| value.position);
            for (listener, _, weight) in listeners.select(self.listeners, position).iter() {
                for (total, level) in levels.iter_mut().zip(mix.levels[listener]) {
                    *total += f64::from(weight) * f64::from(level);
                }
            }
        }
        for (index, bus) in mix.buses.iter().copied().enumerate() {
            let previous = self.reverb.sends[index].map(|send| send.bus);
            let fade = &mut self.reverb.fades[index];
            if bus != previous {
                *fade = FadeState::new_instant(0.0);
            }
            let target =
                (levels[index] * f64::from(self.reverb.level)).min(f64::from(f32::MAX)) as f32;
            if fade.target != target {
                *fade = FadeState::new_transition(
                    fade.current,
                    target,
                    Fade::linear(mix.fades[index]).duration_samples(sample_rate),
                    FadeShape::Linear,
                );
            }
            self.reverb.sends[index] = bus.map(|bus| VoiceSend {
                bus,
                level: fade.current.max(fade.target),
                tap: SendTap::PostFader,
            });
        }
    }

    pub(crate) fn all_sends(&self) -> impl Iterator<Item = &VoiceSend> {
        self.sends.iter().chain(&self.reverb.sends).flatten()
    }

    pub(crate) fn route_send(&self, index: usize) -> Option<VoiceSend> {
        if index < MAX_VOICE_SENDS {
            self.sends[index]
        } else {
            self.reverb
                .sends
                .get(index - MAX_VOICE_SENDS)
                .copied()
                .flatten()
        }
    }

    pub(super) fn prepare_reverb_gains(&mut self, frames: usize, scratch: &mut RenderScratch) {
        for (index, fade) in self.reverb.fades.iter_mut().enumerate() {
            if self.reverb.sends[index].is_none() || !fade.active {
                continue;
            }
            scratch.send_gains.resize(frames, [0.0; MAX_ROUTE_SENDS]);
            let route = MAX_VOICE_SENDS + index;
            scratch.send_modulated[route] = true;
            for gains in &mut scratch.send_gains {
                gains[route] = fade.advance();
            }
        }
    }
}
