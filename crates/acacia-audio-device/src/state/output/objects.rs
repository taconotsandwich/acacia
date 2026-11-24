//! Audio Objects with no endpoint to hand them to. No backend here opens an
//! operating system object API, so every object stays in the mix: the
//! highest-ranked positioned voices on a bus keep their spatializer and the rest
//! fold into the fallback. Ranking runs between frames and reaches the mixer only
//! as commands, so the block size cannot move the result and replay sees it all.

use acacia_audio_core::memory::AudioMemoryInternal;
use std::cmp::Reverse;

use crate::{AudioMixer, AudioState};
use acacia_audio_core::memory::{AudioMemoryCategory, MemoryReservation};
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_mixer::command::OutputCommand;
use acacia_audio_mixer::{command::AudioCommand, schema::output::AudioObjectConfig};
use acacia_audio_spatial::spatial::hrtf::Spatializer;

#[derive(Default)]
pub(crate) struct AudioObjects {
    routing: Option<(AudioObjectConfig, BusId)>,
    objects: Vec<VoiceId>,
    /// Sorted by voice, with the fallback each was last given.
    folded: Vec<(VoiceId, Spatializer)>,
    error: Option<String>,
}
test_access! {

/// The spatializer a play asked for by name.
pub(crate) struct NamedSpatializer {
    name: String,
    _storage: MemoryReservation,
}
}

impl NamedSpatializer {
    test_access! {
        pub(crate) fn new(
            name: &str,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, AudioError> {
            let storage = memory.reserve(AudioMemoryCategory::Dsp, name.len() as u64)?;
            Ok(Self {
                name: name.into(),
                _storage: storage,
            })
        }
    }
}

fn builtin_name(kind: Spatializer) -> &'static str {
    match kind {
        Spatializer::Panning => "panning",
        Spatializer::Hrtf => "hrtf",
    }
}

impl AudioState {
    /// Keep the highest-ranked `max_objects` positioned voices on exactly this
    /// bus as objects, and fold the rest through `fallback`. Rank is priority,
    /// highest first, and then the older voice. A fallback this build cannot
    /// prepare is refused here. Replaces any earlier configuration.
    pub fn set_audio_objects(
        &mut self,
        mixer: &AudioMixer,
        config: &AudioObjectConfig,
    ) -> Result<(), AudioError> {
        config.validate()?;
        let bus = mixer
            .find_bus(&config.bus)
            .ok_or_else(|| AudioError::InvalidBus(config.bus.clone()))?;
        self.prepare_fallback(config.fallback)?;
        self.lanes.output.objects.routing = Some((config.clone(), bus));
        self.lanes.output.objects.error = None;
        Ok(())
    }

    /// Stop ranking. The next update returns every folded voice to the spatializer
    /// it named, or else to the default.
    pub fn clear_audio_objects(&mut self) {
        self.lanes.output.objects.routing = None;
        self.lanes.output.objects.objects.clear();
    }

    pub fn audio_object_config(&self) -> Option<&AudioObjectConfig> {
        let routing = self.lanes.output.objects.routing.as_ref();
        routing.map(|(config, _)| config)
    }

    /// The voices the last update kept as objects, highest rank first.
    pub fn audio_objects(&self) -> &[VoiceId] {
        &self.lanes.output.objects.objects
    }

    /// The voices the last update folded through the fallback, in voice order.
    pub fn folded_audio_objects(&self) -> impl Iterator<Item = VoiceId> + '_ {
        self.lanes.output.objects.folded.iter().map(|voice| voice.0)
    }

    /// Why the last update could not finish; it retries on the next one.
    pub fn audio_objects_error(&self) -> Option<&str> {
        self.lanes.output.objects.error.as_deref()
    }

    fn route_audio_objects(
        &mut self,
        folded: &mut Vec<(VoiceId, Spatializer)>,
    ) -> Result<(), AudioError> {
        let routing = self.lanes.output.objects.routing.as_ref();
        let target = routing.map(|(config, bus)| (*bus, config.max_objects, config.fallback));
        let Some((bus, budget, fallback)) = target else {
            return self.restore_audio_objects(folded, &[]);
        };
        let mut ranked = self.ranked_audio_objects(bus);
        let folding = ranked.split_off(ranked.len().min(budget as usize));
        self.lanes.output.objects.objects = ranked;
        let mut wanted = folding.clone();
        wanted.sort_unstable();
        self.restore_audio_objects(folded, &wanted)?;
        self.fold_audio_objects(folded, &folding, fallback)
    }

    /// Everything that may be an object on `bus`, best first. A voice without a
    /// position never reaches a spatializer and an ambisonic one has its own.
    fn ranked_audio_objects(&self, bus: BusId) -> Vec<VoiceId> {
        let mut ranked: Vec<_> = self
            .voice_pool
            .virtual_voices
            .iter()
            .filter(|voice| voice.bus == bus)
            .filter(|voice| {
                self.tracked_voices.get(&voice.id).is_some_and(|tracked| {
                    tracked.ambisonic.is_none()
                        && tracked.position.lock().is_ok_and(|place| place.is_some())
                        && !tracked.monitor.read().state.is_terminal()
                })
            })
            .map(|voice| (voice.priority, voice.id))
            .collect();
        ranked.sort_unstable_by_key(|(priority, id)| (Reverse(*priority), *id));
        ranked.into_iter().map(|(_, id)| id).collect()
    }

    /// Return folded voices that left the wanted set, and forget finished ones.
    /// Each stays recorded until its command is queued, so a full queue retries.
    fn restore_audio_objects(
        &mut self,
        folded: &mut Vec<(VoiceId, Spatializer)>,
        wanted: &[VoiceId],
    ) -> Result<(), AudioError> {
        let mut result = Ok(());
        folded.retain(|(voice, _)| {
            if result.is_err() || wanted.binary_search(voice).is_ok() {
                return true;
            }
            let Some(tracked) = self.tracked_voices.get(voice) else {
                return false;
            };
            let named = tracked.named_spatializer.as_ref();
            result = self
                .prepare_restored(named.map(|named| named.name.as_str()))
                .and_then(|spatializer| self.send_voice_spatializer(*voice, spatializer));
            result.is_err()
        });
        result
    }

    /// What a voice returns to: the spatializer it named, or else the default. A
    /// named one can be unregistered while the voice plays, and one such voice must
    /// not stop the ranking of all the others, so it takes the default too.
    fn prepare_restored(
        &self,
        named: Option<&str>,
    ) -> Result<
        Option<Box<acacia_audio_spatial::spatial::renderers::PreparedSpatializers>>,
        AudioError,
    > {
        let (sample_rate, memory) = (self.clock.sample_rate(), self.memory());
        match self.spatializers.prepare(named, sample_rate, &memory) {
            Err(AudioError::InvalidParameter {
                name: "spatializer",
                ..
            }) => self.spatializers.prepare(None, sample_rate, &memory),
            prepared => prepared,
        }
    }

    fn fold_audio_objects(
        &mut self,
        folded: &mut Vec<(VoiceId, Spatializer)>,
        folding: &[VoiceId],
        fallback: Spatializer,
    ) -> Result<(), AudioError> {
        for voice in folding {
            let index = folded.binary_search_by_key(voice, |entry| entry.0);
            if index.is_ok_and(|index| folded[index].1 == fallback) {
                continue;
            }
            let spatializer = self.prepare_fallback(fallback)?;
            self.send_voice_spatializer(*voice, spatializer)?;
            match index {
                Ok(index) => folded[index].1 = fallback,
                Err(index) => folded.insert(index, (*voice, fallback)),
            }
        }
        Ok(())
    }
    test_access! {

        fn prepare_fallback(
            &self,
            kind: Spatializer,
        ) -> Result<Option<Box<acacia_audio_spatial::spatial::renderers::PreparedSpatializers>>, AudioError> {
            self.spatializers.prepare(
                Some(builtin_name(kind)),
                self.clock.sample_rate(),
                &self.memory(),
            )
        }
    }

    test_access! {

        fn send_voice_spatializer(
            &self,
            voice_id: VoiceId,
            spatializer: Option<Box<acacia_audio_spatial::spatial::renderers::PreparedSpatializers>>,
        ) -> Result<(), AudioError> {
            self.send_control(AudioCommand::Output(OutputCommand::SetVoiceSpatializer {
                voice_id,
                spatializer,
            }))
        }
    }
}

pub trait AudioStateInternal: Sized {
    fn service_audio_objects(&mut self);
}

impl AudioStateInternal for AudioState {
    fn service_audio_objects(&mut self) {
        let idle = {
            let objects = &self.lanes.output.objects;
            objects.routing.is_none() && objects.folded.is_empty()
        };
        if idle {
            return;
        }
        let mut folded = std::mem::take(&mut self.lanes.output.objects.folded);
        let result = self.route_audio_objects(&mut folded);
        self.lanes.output.objects.folded = folded;
        self.lanes.output.objects.error = result.err().map(|error| error.to_string());
    }
}
