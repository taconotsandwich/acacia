#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_mixer::mixer::state::render::reflections::ReflectionLimitsInternal;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_mixer::mixer::state::render::reflections::ReflectionStorageInternal;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_mixer::mixer::state::{ReflectionLimits, ReflectionStorage};
use std::collections::HashMap;

use super::AudioState;
use acacia_audio_core::{AudioError, VoiceId};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_mixer::command::AudioCommand;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_mixer::command::ReflectCommand;
use acacia_audio_spatial::schema::AudioReflectSettings;
use acacia_audio_spatial::spatial::paths::VoiceTap;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_spatial::spatial::rooms::emitters::VoiceEmitter;

#[derive(Default)]
pub(crate) struct ReflectState {
    settings: AudioReflectSettings,
    /// Why the settings document is not in force.
    document_issue: Option<String>,
    /// Where multi-position emitters place the voices their entities play.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    emitters: HashMap<VoiceId, VoiceEmitter>,
    /// What the mixer last accepted for each voice.
    published: HashMap<VoiceId, Box<[VoiceTap]>>,
    /// What the mixer's storage was last built to hold.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    limits: Option<ReflectionLimits>,
    /// The runtime those two describe. A new runtime starts with nothing.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    runtime_generation: u64,
}

impl AudioState {
    /// How rooms turn into early reflections.
    pub fn reflection_settings(&self) -> &AudioReflectSettings {
        &self.lanes.reflect.settings
    }

    /// Takes effect on the next room update.
    pub fn set_reflection_settings(
        &mut self,
        settings: AudioReflectSettings,
    ) -> Result<(), AudioError> {
        settings.validate()?;
        self.lanes.reflect.settings = settings;
        Ok(())
    }

    /// Why the project's settings document is not in force, while the last good
    /// settings stay.
    pub fn reflection_settings_issue(&self) -> Option<&str> {
        self.lanes.reflect.document_issue.as_deref()
    }

    /// The taps the last update published for this voice, each with where it
    /// seems to come from relative to the voice.
    pub fn voice_reflections(&self, voice: VoiceId) -> &[VoiceTap] {
        self.lanes
            .reflect
            .published
            .get(&voice)
            .map_or(&[], |taps| taps)
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl AudioState {
    pub(crate) fn voice_emitter(&self, voice: VoiceId) -> Option<&VoiceEmitter> {
        self.lanes.reflect.emitters.get(&voice)
    }

    pub(crate) fn has_voice_emitters(&self) -> bool {
        !self.lanes.reflect.emitters.is_empty()
    }

    /// Whether anything is published, on this runtime, that an update has to
    /// take back.
    pub(crate) fn has_published_taps(&mut self) -> bool {
        if self.lanes.reflect.runtime_generation != self.runtime_generation {
            self.lanes.reflect.runtime_generation = self.runtime_generation;
            self.lanes.reflect.published.clear();
            self.lanes.reflect.limits = None;
        }
        !self.lanes.reflect.published.is_empty()
    }

    /// Bring the mixer in line with `desired`, a voice appearing there only with
    /// taps to render. Storage is built here and sent ahead of the taps that
    /// need it, so the mixer never sizes anything. What a full queue refuses is
    /// still different next update, and goes again then.
    pub(crate) fn publish_voice_taps(
        &mut self,
        desired: HashMap<VoiceId, Box<[VoiceTap]>>,
        issues: &mut Vec<String>,
    ) {
        if !desired.is_empty() && !self.prepare_reflection_storage(&desired, issues) {
            return;
        }
        for (voice_id, taps) in desired.iter() {
            if self.lanes.reflect.published.get(voice_id) == Some(taps) {
                continue;
            }
            let command = ReflectCommand::SetVoiceTaps {
                voice_id: *voice_id,
                taps: taps.clone(),
            };
            if self.send_control(AudioCommand::Reflect(command)).is_ok() {
                self.lanes.reflect.published.insert(*voice_id, taps.clone());
            }
        }
        let gone: Vec<_> = self
            .lanes
            .reflect
            .published
            .keys()
            .filter(|voice| !desired.contains_key(voice))
            .copied()
            .collect();
        for voice_id in gone {
            let command = ReflectCommand::SetVoiceTaps {
                voice_id,
                taps: Box::default(),
            };
            if self.send_control(AudioCommand::Reflect(command)).is_ok() {
                self.lanes.reflect.published.remove(&voice_id);
            }
        }
    }

    /// Whether the mixer can hold `desired`. Storage only grows while a runtime
    /// lives, and what fades out needs room beside what fades in, so taps get
    /// twice what they ask for.
    fn prepare_reflection_storage(
        &mut self,
        desired: &HashMap<VoiceId, Box<[VoiceTap]>>,
        issues: &mut Vec<String>,
    ) -> bool {
        let settings = self.lanes.reflect.settings;
        let reach = if settings.enabled {
            let frames_per_meter = self.clock.sample_rate() as f32 / self.speed_of_sound;
            (settings.max_distance * frames_per_meter).ceil() as u32
        } else {
            0
        };
        let delay_frames = desired
            .values()
            .flatten()
            .map(|tap| tap.delay_frames)
            .max()
            .unwrap_or(0)
            .max(reach);
        let taps = desired.values().map(|taps| taps.len()).max().unwrap_or(0);
        let physical = self.runtime_config.physical_voices.clamp(1, 256);
        let demand = ReflectionLimits {
            slots: physical,
            // Every voice the mixer can hold, and as many it has yet to retire.
            entries: self
                .runtime_config
                .virtual_voices
                .max(physical)
                .saturating_mul(4),
            delay_frames,
            taps: (taps as u32).max(4).saturating_mul(2),
            max_frames: self.runtime_config.buffer_size.max(1),
        };
        let current = self.lanes.reflect.limits;
        if current.is_some_and(|limits| limits.covers(&demand)) {
            return true;
        }
        let limits = current.map_or(demand, |limits| limits.union(&demand));
        let storage = match ReflectionStorage::new(limits, &self.memory()) {
            Ok(storage) => storage,
            Err(error) => {
                issues.push(format!("early reflections: {error}"));
                return false;
            }
        };
        let command = ReflectCommand::Prepare {
            storage: Box::new(storage),
        };
        if self.send_control(AudioCommand::Reflect(command)).is_err() {
            return false;
        }
        self.lanes.reflect.limits = Some(limits);
        true
    }
}

pub trait AudioStateInternal: Sized {
    fn published_reflections(&self) -> impl Iterator<Item = (VoiceId, &[VoiceTap])>;

    fn set_reflection_settings_issue(&mut self, issue: Option<String>);
}

impl AudioStateInternal for AudioState {
    fn published_reflections(&self) -> impl Iterator<Item = (VoiceId, &[VoiceTap])> {
        self.lanes
            .reflect
            .published
            .iter()
            .map(|(voice, taps)| (*voice, &**taps))
    }

    fn set_reflection_settings_issue(&mut self, issue: Option<String>) {
        self.lanes.reflect.document_issue = issue;
    }
}

pub trait AudioStateBoundary2Internal: Sized {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    /// Takes effect on the next room update.
    fn set_voice_emitters(&mut self, emitters: HashMap<VoiceId, VoiceEmitter>);
}

impl AudioStateBoundary2Internal for AudioState {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    /// Takes effect on the next room update.
    fn set_voice_emitters(&mut self, emitters: HashMap<VoiceId, VoiceEmitter>) {
        self.lanes.reflect.emitters = emitters;
    }
}
