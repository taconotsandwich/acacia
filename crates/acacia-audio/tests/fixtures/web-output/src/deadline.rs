use acacia_audio::dsp::{DspEffect, DspEffectKind, DspParam};
use wasm_bindgen::prelude::*;

// Fault injection: one deliberately late callback proves that the worklet's
// diagnostic clock runs in its own global scope, without a Window.
pub struct DeadlineProbe(pub bool);

#[wasm_bindgen(inline_js = "export function acceptance_now() { return Date.now(); }")]
extern "C" {
    fn acceptance_now() -> f64;
}

impl DspEffect for DeadlineProbe {
    fn process(&mut self, _: &mut [f32], _: usize, _: usize, _: u32) {
        if std::mem::take(&mut self.0) {
            let start = acceptance_now();
            while acceptance_now() - start < 30.0 {
                std::hint::spin_loop();
            }
        }
    }
    fn reset(&mut self) {
        self.0 = false;
    }
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, _: usize, _: f32) -> bool {
        false
    }
    fn param(&self, _: usize) -> Option<f32> {
        None
    }
    fn params(&self) -> &'static [DspParam] {
        &[]
    }
    fn name(&self) -> &'static str {
        "Acceptance deadline probe"
    }
    fn kind(&self) -> DspEffectKind {
        DspEffectKind::Gain
    }
}
