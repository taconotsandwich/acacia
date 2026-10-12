use acacia_audio::dsp::{DspEffect, DspEffectKind, DspParam};
use std::sync::atomic::{AtomicUsize, Ordering};
use wasm_bindgen::prelude::*;

pub static DELAYS: AtomicUsize = AtomicUsize::new(0);
pub static DROPS: AtomicUsize = AtomicUsize::new(0);

// DSP runs in the producer. Delaying it must starve worklet consumption,
// without putting conversion or fault injection in the device callback.
pub struct DeadlineProbe(pub bool);

// The producer buffers two blocks, about 21 ms at the default 48 kHz and 512
// frames. The stall outlasts them many times over, so the worklet still
// underruns when a loaded host's audio clock runs behind wall time.
const STALL_MS: f64 = 300.0;

impl Drop for DeadlineProbe {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Ordering::Relaxed);
    }
}

#[wasm_bindgen(inline_js = "export function acceptance_now() { return Date.now(); }")]
extern "C" {
    fn acceptance_now() -> f64;
}

impl DspEffect for DeadlineProbe {
    fn process(
        &mut self,
        _: &mut [f32],
        _: usize,
        _: usize,
        _: u32,
        _sidechain: Option<acacia_audio::DspSidechain<'_>>,
    ) {
        if std::mem::take(&mut self.0) {
            let start = acceptance_now();
            while acceptance_now() - start < STALL_MS {
                std::hint::spin_loop();
            }
            DELAYS.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn reset(&mut self) {
        self.0 = false;
    }
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, _: usize, _: acacia_audio::dsp::DspValue<'_>) -> bool {
        false
    }
    fn param(&self, _: usize) -> Option<acacia_audio::dsp::DspValue<'_>> {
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
