use super::*;
use crate::spatial::voice::SpatialVoiceState;

#[cfg(test)]
#[path = "../../../tests/spatial/listener_render.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../tests/spatial/layout_render.rs"]
mod layout_tests;

pub(super) fn advance_virtual_gains(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    scratch: &mut RenderScratch,
) {
    voice.fade.advance_frames(shape.frames as u32);
    voice.seek_ramp.advance_frames(shape.frames as u32);
    for frame in 0..shape.frames {
        pan_at(
            &voice.pan_automation,
            voice.pan,
            &mut voice.modulators,
            shape,
            &scratch.sidechain_inputs,
            frame,
        );
    }
    scratch.processed.fill(0.0);
    apply_fader(voice, shape, scratch);
}

pub(super) fn apply_voice_gains(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerSet,
    scratch: &mut RenderScratch,
    spatial_state: &mut SpatialVoiceState,
) {
    if let Some(spatial) = &voice.spatial {
        let mix = listener.select(voice.listeners, spatial.position);
        let gains = spatial_state.configure(
            spatial,
            &mix,
            shape.sample_rate,
            voice.spatializer.as_deref_mut(),
        );
        for frame in 0..shape.frames {
            let pan = pan_at(
                &voice.pan_automation,
                voice.pan,
                &mut voice.modulators,
                shape,
                &scratch.sidechain_inputs,
                frame,
            );
            let gain = voice.fade.advance() * voice.seek_ramp.advance();
            let start = frame * shape.channels;
            scratch.processed[start..start + shape.channels].fill(0.0);
            for (index, _, _) in mix.iter() {
                let state = &mut spatial_state.listeners[index];
                let renderer = match voice.spatializer.as_deref_mut() {
                    Some(custom) => custom.renderer_mut(index),
                    None => state.renderer.as_mut(),
                };
                let gain = gain * gains[index];
                if let Some([left, right]) = shape.stereo_pair {
                    let (pan_left, pan_right) = pan_balance_gains(pan);
                    let input = std::array::from_fn(|channel| {
                        state.filter.process(
                            scratch
                                .channel_matched
                                .get(start + [left, right][channel])
                                .copied()
                                .unwrap_or(0.0),
                            channel,
                        )
                    });
                    let stereo = renderer.process(input);
                    scratch.processed[start + left] += stereo[0] * gain * pan_left;
                    scratch.processed[start + right] += stereo[1] * gain * pan_right;
                } else {
                    for channel in 0..shape.channels {
                        let input = scratch
                            .channel_matched
                            .get(start + channel)
                            .copied()
                            .unwrap_or(0.0);
                        scratch.processed[start + channel] +=
                            state.filter.process(input, channel) * gain;
                    }
                }
            }
        }

        apply_fader(voice, shape, scratch);
        return;
    }

    spatial_state.deactivate(voice.spatializer.as_deref_mut());
    if let Some([left, right]) = shape.stereo_pair {
        for frame in 0..shape.frames {
            let pan = pan_at(
                &voice.pan_automation,
                voice.pan,
                &mut voice.modulators,
                shape,
                &scratch.sidechain_inputs,
                frame,
            );
            let (left_gain, right_gain) = if voice.mix_matrix.is_some() {
                pan_balance_gains(pan)
            } else {
                constant_power_pan(pan * std::f32::consts::FRAC_PI_2)
            };
            let gain = voice.fade.advance() * voice.seek_ramp.advance();
            scratch.processed[frame * 2 + left] = scratch
                .channel_matched
                .get(frame * 2 + left)
                .copied()
                .unwrap_or(0.0)
                * gain
                * left_gain;
            scratch.processed[frame * 2 + right] = scratch
                .channel_matched
                .get(frame * 2 + right)
                .copied()
                .unwrap_or(0.0)
                * gain
                * right_gain;
        }
    } else {
        for frame in 0..shape.frames {
            pan_at(
                &voice.pan_automation,
                voice.pan,
                &mut voice.modulators,
                shape,
                &scratch.sidechain_inputs,
                frame,
            );
            let gain = voice.fade.advance() * voice.seek_ramp.advance();
            let start = frame * shape.channels;
            for sample in start..start + shape.channels {
                scratch.processed[sample] =
                    scratch.channel_matched.get(sample).copied().unwrap_or(0.0) * gain;
            }
        }
    }
    apply_fader(voice, shape, scratch);
}

fn pan_at(
    curve: &crate::AutomationCurve,
    base: f32,
    modulators: &mut crate::voice::effect_modulation::Modulators,
    shape: RenderCallbackShape,
    inputs: &crate::voice::sidechain::SidechainInputs,
    frame: usize,
) -> f32 {
    let base = curve
        .value_at(shape.dsp_sample.saturating_add(frame as u64))
        .unwrap_or(base);
    crate::voice::modulation::evaluate(
        modulators,
        crate::ModulationTarget::Pan,
        f64::from(base),
        shape.sample_rate,
        inputs,
        frame,
    )
    .clamp(-1.0, 1.0) as f32
}

fn pan_balance_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    if pan < 0.0 {
        (1.0, 1.0 + pan)
    } else {
        (1.0 - pan, 1.0)
    }
}

fn apply_fader(voice: &mut ActiveVoice, shape: RenderCallbackShape, scratch: &mut RenderScratch) {
    scratch.pre_fader.extend_from_slice(&scratch.processed);
    for (index, frame) in scratch
        .processed
        .chunks_exact_mut(shape.channels)
        .enumerate()
    {
        let base = f64::from(voice.volume_fade.advance())
            * f64::from(
                voice
                    .gain_automation
                    .value_at(shape.dsp_sample.saturating_add(index as u64))
                    .unwrap_or(1.0),
            );
        let volume = crate::voice::modulation::evaluate(
            &mut voice.modulators,
            crate::ModulationTarget::Volume,
            base,
            shape.sample_rate,
            &scratch.sidechain_inputs,
            index,
        )
        .clamp(0.0, f64::from(f32::MAX)) as f32;
        let ducking = voice.advance_ducking(
            shape
                .dsp_sample
                .saturating_add(index as u64)
                .saturating_add(1),
        );
        let volume = volume * ducking;
        for sample in frame {
            *sample *= volume;
        }
    }
}
