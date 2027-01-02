use super::{ActiveVoice, MixerEngine, RenderScratch};
use acacia_audio_capture_api::FadeState;
use acacia_audio_clock::FadeInternal;
use acacia_audio_clock::{AudioFade, AudioSendTap};
use acacia_audio_effects::CurveShape;
use acacia_audio_spatial::ListenerSet;
use acacia_audio_spatial::MAX_REVERB_BUSES;
use acacia_audio_spatial::ZoneMix;
use acacia_audio_voice::voice::routing::{MAX_VOICE_SENDS, VoiceSend};
use acacia_audio_voice::voice::source::AudioPlaybackState;

pub(crate) const MAX_ROUTE_SENDS: usize = MAX_VOICE_SENDS + MAX_REVERB_BUSES;

#[derive(Debug)]
pub struct ReverbSends {
    pub level: f32,
    pub sends: [Option<VoiceSend>; MAX_REVERB_BUSES],
    pub fades: [FadeState; MAX_REVERB_BUSES],
    pub fade_seconds: [f32; MAX_REVERB_BUSES],
    pub drain_frames: [Option<u32>; MAX_REVERB_BUSES],
}

impl Default for ReverbSends {
    fn default() -> Self {
        Self {
            level: 1.0,
            sends: [None; MAX_REVERB_BUSES],
            fades: std::array::from_fn(|_| FadeState::new_instant(0.0)),
            fade_seconds: [0.0; MAX_REVERB_BUSES],
            drain_frames: [None; MAX_REVERB_BUSES],
        }
    }
}

impl ReverbSends {
    pub(crate) fn has_active_routes(&self) -> bool {
        self.sends.iter().any(Option::is_some) || self.fades.iter().any(|fade| fade.active || fade.current > 0.0)
    }
}

impl MixerEngine {
    pub(super) fn prepare_reverb_zones(&mut self, sample_rate: u32, frames: u32) {
        let has_buses = self.reverb_sends.buses().iter().any(Option::is_some);
        let has_retiring = self
            .active_voices
            .slots()
            .iter()
            .flatten()
            .any(|voice| voice.reverb.has_active_routes());
        if !has_buses && !has_retiring {
            return;
        }
        let mix = self.reverb_sends.mix(&self.listeners);
        let compensation_budget = self.compensation.as_ref().map_or(0, |comp| comp.active_budget_frames());
        for voice in self.active_voices.slots_mut().iter_mut().flatten() {
            if voice.state == AudioPlaybackState::Paused || self.graph.paused(voice.bus) {
                continue;
            }
            voice.prepare_reverb(&mix, &self.listeners, sample_rate, frames, compensation_budget);
        }
    }

    pub(super) fn publish_reverb_telemetry(&self) {
        self.reverb_telemetry.publish(
            self.reverb_sends.buses(),
            self.active_voices.slots().iter().flatten().map(|voice| &voice.reverb),
        );
    }
}

impl ActiveVoice {
    fn prepare_reverb(
        &mut self,
        mix: &ZoneMix,
        listeners: &ListenerSet,
        sample_rate: u32,
        frames: u32,
        compensation_budget: u32,
    ) {
        let mut levels = [0.0f64; MAX_REVERB_BUSES];
        if self.spatial.is_some() || self.ambisonic.is_some() {
            let position = self.spatial.as_ref().map_or(glam::Vec3::ZERO, |value| value.position);
            for (listener, _, weight) in listeners.select(self.listeners, position).iter() {
                for (total, level) in levels.iter_mut().zip(mix.levels[listener]) {
                    *total += f64::from(weight) * level;
                }
            }
        }
        for (index, next_bus) in mix.buses.iter().copied().enumerate() {
            let previous = self.reverb.sends[index].map(|send| send.bus);
            let fade = &mut self.reverb.fades[index];
            let mut active_bus = next_bus;
            let mut target = (levels[index] * f64::from(self.reverb.level)).min(f64::from(f32::MAX)) as f32;
            match (previous, next_bus) {
                (Some(old_bus), None) if fade.current > 0.0 || fade.active => {
                    active_bus = Some(old_bus);
                    target = 0.0;
                    self.reverb.drain_frames[index] = None;
                }
                (Some(old_bus), None) => {
                    active_bus = Some(old_bus);
                    target = 0.0;
                }
                (Some(old_bus), Some(new_bus)) if old_bus != new_bus => {
                    *fade = FadeState::new_instant(0.0);
                    self.reverb.fade_seconds[index] = 0.0;
                    self.reverb.drain_frames[index] = None;
                }
                (None, Some(_)) => {
                    *fade = FadeState::new_instant(0.0);
                    self.reverb.fade_seconds[index] = 0.0;
                    self.reverb.drain_frames[index] = None;
                }
                _ => {
                    self.reverb.drain_frames[index] = None;
                }
            }
            if let Some(secs) = mix.fades[index]
                && next_bus == active_bus
            {
                self.reverb.fade_seconds[index] = secs;
            }
            let duration_secs = match mix.fades[index] {
                Some(secs) if next_bus == active_bus => secs,
                _ => self.reverb.fade_seconds[index],
            };
            if fade.target != target {
                *fade = FadeState::new_transition(
                    fade.current,
                    target,
                    AudioFade::linear(duration_secs).duration_samples(sample_rate),
                    CurveShape::Linear,
                );
            }
            if next_bus.is_none() && !fade.active && fade.current == 0.0 {
                if previous.is_some() {
                    let remaining = self.reverb.drain_frames[index].unwrap_or(compensation_budget);
                    if remaining > 0 {
                        self.reverb.drain_frames[index] = Some(remaining.saturating_sub(frames));
                    } else {
                        active_bus = None;
                        self.reverb.fade_seconds[index] = 0.0;
                        self.reverb.drain_frames[index] = None;
                    }
                } else {
                    active_bus = None;
                    self.reverb.fade_seconds[index] = 0.0;
                    self.reverb.drain_frames[index] = None;
                }
            }
            self.reverb.sends[index] = active_bus.map(|bus| VoiceSend {
                bus,
                level: fade.current.max(fade.target),
                tap: AudioSendTap::PostFader,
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
            self.reverb.sends.get(index - MAX_VOICE_SENDS).copied().flatten()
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

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../../tests/mixer/state/reverb_zones.rs"]
mod tests;
