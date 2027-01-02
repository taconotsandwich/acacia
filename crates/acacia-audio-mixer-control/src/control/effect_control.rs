use acacia_audio_clock::clock::automation::AutomationTrack;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_effects::AudioEffectParameterIdInternal as _;
use acacia_audio_effects::effects::PreparedAudioEffectParameterValue;
use acacia_audio_effects::effects::{
    AudioEffectKind, AudioEffectParameterId, AudioEffectParameterInfo, AudioEffectParameterShape,
    AudioEffectParameterValue, AudioEffectProcessor,
};
use std::borrow::Cow;
use std::ops::Deref;
use std::sync::Arc;

#[derive(Debug)]
pub struct EffectParameters {
    parameters: Box<[AudioEffectParameterInfo]>,
    _storage: MemoryReservation,
}

impl Deref for EffectParameters {
    type Target = [AudioEffectParameterInfo];
    fn deref(&self) -> &[AudioEffectParameterInfo] {
        &self.parameters
    }
}

impl EffectParameters {
    fn new(parameters: &[AudioEffectParameterInfo], memory: &AudioMemory) -> Result<Arc<Self>, AudioError> {
        let nested: usize = parameters
            .iter()
            .map(|param| {
                let name = match &param.name {
                    Cow::Owned(name) => name.len(),
                    Cow::Borrowed(_) => 0,
                };
                let data = match &param.shape {
                    AudioEffectParameterShape::Data {
                        default: Cow::Owned(bytes),
                        ..
                    } => bytes.len(),
                    _ => 0,
                };
                name + data
            })
            .sum();
        let bytes = arc_storage_bytes::<Self>() + std::mem::size_of_val(parameters) + nested;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        Ok(Arc::new(Self {
            parameters: parameters.into(),
            _storage: storage,
        }))
    }
}

#[derive(Debug)]
pub struct EffectControl {
    pub(crate) automation: Box<[AutomationTrack]>,
    pub generation: u64,
    pub latency_frames: usize,
    pub load_state: AudioEffectLoadState,
    pub kind: AudioEffectKind,
    pub bypass: bool,
    pub sidechain: Option<acacia_audio_core::AudioBusId>,
    pub parameters: Arc<EffectParameters>,
    pub values: Vec<PreparedAudioEffectParameterValue>,
    pub(super) snapshot_values: Box<[Option<f32>]>,
    _load_error_storage: Option<MemoryReservation>,
    _storage: MemoryReservation,
}

impl EffectControl {
    pub(crate) fn update_sidechain(&mut self, key: Option<acacia_audio_core::AudioBusId>, delay: usize) {
        let old_delay = if self.sidechain.is_some() { delay } else { 0 };
        let new_delay = if key.is_some() { delay } else { 0 };
        self.latency_frames = self.latency_frames.saturating_sub(old_delay).saturating_add(new_delay);
        self.sidechain = key;
    }

    pub(crate) fn from_effect(effect: &dyn AudioEffectProcessor, memory: &AudioMemory) -> Result<Self, AudioError> {
        let descriptors = effect.params();
        if descriptors.len() > acacia_audio_effects::effects::MAX_AUDIO_EFFECT_PARAMETERS {
            return Err(invalid("effect", "too many effect parameters"));
        }
        for parameter in descriptors {
            parameter.validate()?;
        }
        let bytes = descriptors.len()
            * (size_of::<AutomationTrack>()
                + size_of::<PreparedAudioEffectParameterValue>()
                + size_of::<Option<f32>>());
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        let parameters = EffectParameters::new(descriptors, memory)?;
        let mut values = Vec::with_capacity(descriptors.len());
        for (index, parameter) in descriptors.iter().enumerate() {
            values.push(acacia_audio_effects::PreparedAudioEffectParameterValue::new(
                &effect
                    .param(index)
                    .unwrap_or_else(|| acacia_audio_effects::engine::default_value(parameter)),
                memory,
            )?);
        }
        Ok(Self {
            automation: (0..descriptors.len()).map(|_| Default::default()).collect(),
            generation: next_effect_generation(),
            latency_frames: effect.latency_frames(),
            load_state: AudioEffectLoadState::Ready,
            kind: effect.kind(),
            bypass: false,
            sidechain: effect.sidechain(),
            parameters,
            values,
            snapshot_values: vec![None; descriptors.len()].into_boxed_slice(),
            _load_error_storage: None,
            _storage: storage,
        })
    }

    #[cfg(feature = "convolution")]
    pub(crate) fn set_load_state(&mut self, state: AudioEffectLoadState) {
        self.load_state = state;
        self._load_error_storage = None;
    }

    #[cfg(feature = "convolution")]
    pub(crate) fn set_load_error(&mut self, error: &AudioError) {
        let (text, storage) = acacia_audio_core::memory::error::message(
            error,
            &self._storage,
            "Effect loading failed; error detail exceeded the audio memory budget",
        );
        self.load_state = AudioEffectLoadState::Failed(text);
        self._load_error_storage = storage;
    }

    pub(crate) fn automation_bounds(&self, parameter: AudioEffectParameterId) -> Result<(f32, f32), AudioError> {
        let index = parameter.index_on(self.kind)?;
        let (min, max, _) = self
            .parameters
            .get(index)
            .and_then(acacia_audio_effects::engine::float_bounds)
            .ok_or_else(|| invalid("automation", "requires a float effect parameter"))?;
        if (self.kind == AudioEffectKind::Limiter && index == acacia_audio_effects::effects::Limiter::LOOKAHEAD_MS)
            || (self.kind == AudioEffectKind::MultibandDynamics
                && index == acacia_audio_effects::effects::MultibandDynamics::LOOKAHEAD_MS)
        {
            return Err(invalid(
                "automation",
                "latency-changing lookahead requires a prepared routing update",
            ));
        }
        Ok((min, max))
    }
}

fn next_effect_generation() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |value| value.checked_add(1))
        .expect("audio effect generation space exhausted")
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum AudioEffectLoadState {
    Ready,
    NeedsImpulse,
    Loading,
    Failed(Cow<'static, str>),
}
fn invalid(name: &'static str, reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name, reason }
}

#[cfg(test)]
#[path = "../tests/control/effect_control_memory.rs"]
pub(crate) mod tests;

pub trait EffectControlInternal: Sized {
    fn clamp_value<'a>(
        &self,
        index: usize,
        value: AudioEffectParameterValue<'a>,
    ) -> Result<AudioEffectParameterValue<'a>, AudioError>;

    fn from_effect(effect: &dyn AudioEffectProcessor, memory: &AudioMemory) -> Result<Self, AudioError>;

    fn update_sidechain(&mut self, key: Option<acacia_audio_core::AudioBusId>, delay: usize);

    fn automation_bounds(&self, parameter: AudioEffectParameterId) -> Result<(f32, f32), AudioError>;

    fn automation(&self) -> &[AutomationTrack];

    fn automation_mut(&mut self) -> &mut [AutomationTrack];

    #[cfg(feature = "convolution")]
    fn set_load_state(&mut self, state: AudioEffectLoadState);

    #[cfg(feature = "convolution")]
    fn set_load_error(&mut self, error: &AudioError);
}

impl EffectControlInternal for EffectControl {
    fn clamp_value<'a>(
        &self,
        index: usize,
        value: AudioEffectParameterValue<'a>,
    ) -> Result<AudioEffectParameterValue<'a>, AudioError> {
        acacia_audio_effects::engine::clamp_value(
            self.parameters
                .get(index)
                .ok_or_else(|| invalid("index", "unknown effect parameter"))?,
            value,
        )
    }

    fn from_effect(effect: &dyn AudioEffectProcessor, memory: &AudioMemory) -> Result<Self, AudioError> {
        EffectControl::from_effect(effect, memory)
    }

    fn update_sidechain(&mut self, key: Option<acacia_audio_core::AudioBusId>, delay: usize) {
        EffectControl::update_sidechain(self, key, delay)
    }

    fn automation_bounds(&self, parameter: AudioEffectParameterId) -> Result<(f32, f32), AudioError> {
        EffectControl::automation_bounds(self, parameter)
    }

    fn automation(&self) -> &[AutomationTrack] {
        &self.automation
    }

    fn automation_mut(&mut self) -> &mut [AutomationTrack] {
        &mut self.automation
    }

    #[cfg(feature = "convolution")]
    fn set_load_state(&mut self, state: AudioEffectLoadState) {
        EffectControl::set_load_state(self, state)
    }

    #[cfg(feature = "convolution")]
    fn set_load_error(&mut self, error: &AudioError) {
        EffectControl::set_load_error(self, error)
    }
}
