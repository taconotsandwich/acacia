use acacia_audio_effects::{
    effects::AudioEffectKind, effects::AudioEffectParameterInfo, effects::AudioEffectParameterValue,
    effects::AudioEffectProcessor, effects::AudioEffectSidechain,
};

pub struct TypedEffect {
    pub parameters: Vec<AudioEffectParameterInfo>,
    pub values: Vec<AudioEffectParameterValue<'static>>,
}

impl TypedEffect {
    pub fn new() -> Self {
        let mut data = Vec::with_capacity(16);
        data.push(1);
        Self {
            parameters: vec![
                AudioEffectParameterInfo::new("gain", 0.0, 4.0, 1.0),
                acacia_audio_effects::engine::integer_parameter("steps", -4, 4, 1),
                acacia_audio_effects::engine::boolean_parameter("enabled", true),
                acacia_audio_effects::engine::data_parameter("curve", 16, &[1]),
            ],
            values: vec![
                1.0.into(),
                1.into(),
                true.into(),
                AudioEffectParameterValue::Data(data.into()),
            ],
        }
    }
}

impl Default for TypedEffect {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEffectProcessor for TypedEffect {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _: u32,
        _sidechain: Option<AudioEffectSidechain<'_>>,
    ) {
        let AudioEffectParameterValue::Integer(steps) = self.values[1] else {
            unreachable!()
        };
        let AudioEffectParameterValue::Boolean(enabled) = self.values[2] else {
            unreachable!()
        };
        let AudioEffectParameterValue::Data(data) = &self.values[3] else {
            unreachable!()
        };
        let gain = acacia_audio_effects::engine::float_value(&self.values[0]).unwrap()
            * steps as f32
            * u8::from(enabled) as f32
            * data.first().copied().unwrap_or_default() as f32;
        for sample in &mut buffer[..frames * channels] {
            *sample *= gain;
        }
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, index: usize, value: AudioEffectParameterValue<'_>) -> bool {
        let Some(parameter) = self.parameters.get(index) else {
            return false;
        };
        let Ok(value) = acacia_audio_effects::engine::clamp_value(parameter, value) else {
            return false;
        };
        match (&mut self.values[index], value) {
            (
                AudioEffectParameterValue::Data(std::borrow::Cow::Owned(storage)),
                AudioEffectParameterValue::Data(data),
            ) => {
                storage.clear();
                storage.extend_from_slice(&data);
            }
            (slot, value) => *slot = value.into_owned(),
        }
        true
    }
    fn param(&self, index: usize) -> Option<AudioEffectParameterValue<'_>> {
        self.values.get(index).map(acacia_audio_effects::engine::borrowed_value)
    }
    fn params(&self) -> &[AudioEffectParameterInfo] {
        &self.parameters
    }
    fn name(&self) -> &str {
        "Typed"
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Custom
    }
}
