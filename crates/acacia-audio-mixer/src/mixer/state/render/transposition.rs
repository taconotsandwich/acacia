use super::*;

use acacia_audio_voice::voice::effect_modulation::Modulators;
use acacia_audio_voice::voice::modulation::ModulationCombinationInternal;

/// Controls follow emitted DSP frames, including silent frames during tape
/// stops or source starvation. Source reads may consume many native frames
/// at once and must not advance the modulator for those prefetched frames.
pub(super) fn prepare(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    scratch: &mut RenderScratch,
) -> Option<Modulators> {
    scratch.transpositions.clear();
    let base = voice.time_stretch.as_ref()?.options.transpose_semitones;
    let before = if voice.modulators.iter().flatten().any(|m| {
        matches!(
            m.target(),
            acacia_audio_voice::voice::modulation::AudioModulationTarget::Transposition { .. }
        )
    }) {
        Some(voice.modulators)
    } else {
        None
    };
    if before.is_none() && voice.transpose_automation.points().is_empty() {
        return None;
    }
    for frame in 0..shape.frames {
        let mut value = f64::from(
            voice
                .transpose_automation
                .value_at(shape.dsp_sample.saturating_add(frame as u64))
                .unwrap_or(base),
        );
        for (slot, modulator) in voice.modulators.iter_mut().enumerate() {
            let Some(modulator) = modulator else { continue };
            let acacia_audio_voice::voice::modulation::AudioModulationTarget::Transposition { amount } =
                modulator.target()
            else {
                continue;
            };
            let source = modulator.next(shape.sample_rate, scratch.sidechain_inputs.level(slot, frame));
            value = modulator
                .combination()
                .apply(value, f64::from(amount) * f64::from(source));
        }
        scratch.transpositions.push(value.clamp(-24.0, 24.0) as f32);
    }
    before
}
