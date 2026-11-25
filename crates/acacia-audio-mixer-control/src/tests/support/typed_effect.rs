use acacia_audio_effects::{
    dsp::DspEffect, dsp::DspEffectKind, dsp::DspParam, dsp::DspSidechain, dsp::DspValue,
};

pub struct TypedEffect {
    pub parameters: Vec<DspParam>,
    pub values: Vec<DspValue<'static>>,
}

impl TypedEffect {
    pub fn new() -> Self {
        let mut data = Vec::with_capacity(16);
        data.push(1);
        Self {
            parameters: vec![
                DspParam::new("gain", 0.0, 4.0, 1.0),
                DspParam::integer("steps", -4, 4, 1),
                DspParam::boolean("enabled", true),
                DspParam::data("curve", 16, &[1]),
            ],
            values: vec![
                1.0.into(),
                1.into(),
                true.into(),
                DspValue::Data(data.into()),
            ],
        }
    }
}

impl Default for TypedEffect {
    fn default() -> Self {
        Self::new()
    }
}

impl DspEffect for TypedEffect {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _: u32,
        _sidechain: Option<DspSidechain<'_>>,
    ) {
        let DspValue::Integer(steps) = self.values[1] else {
            unreachable!()
        };
        let DspValue::Boolean(enabled) = self.values[2] else {
            unreachable!()
        };
        let DspValue::Data(data) = &self.values[3] else {
            unreachable!()
        };
        let gain = self.values[0].float().unwrap()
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
    fn set_param(&mut self, index: usize, value: DspValue<'_>) -> bool {
        let Some(parameter) = self.parameters.get(index) else {
            return false;
        };
        let Ok(value) = parameter.clamp(value) else {
            return false;
        };
        match (&mut self.values[index], value) {
            (DspValue::Data(std::borrow::Cow::Owned(storage)), DspValue::Data(data)) => {
                storage.clear();
                storage.extend_from_slice(&data);
            }
            (slot, value) => *slot = value.into_owned(),
        }
        true
    }
    fn param(&self, index: usize) -> Option<DspValue<'_>> {
        self.values.get(index).map(DspValue::borrowed)
    }
    fn params(&self) -> &[DspParam] {
        &self.parameters
    }
    fn name(&self) -> &str {
        "Typed"
    }
    fn kind(&self) -> DspEffectKind {
        DspEffectKind::Custom
    }
}
