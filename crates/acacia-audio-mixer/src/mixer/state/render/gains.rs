use super::*;

use crate::spatial::voice::SpatialVoiceState;

use acacia_audio_spatial::PreparedSpatializersInternal;
use acacia_audio_spatial::VoicePathsInternal;

#[cfg(test)]
#[path = "../../../tests/spatial/listener_render.rs"]
mod tests;

pub(super) fn advance_virtual_gains(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    scratch: &mut RenderScratch,
) {
    let pan_modulated = has_modulation(
        voice,
        acacia_audio_voice::voice::modulation::ModulationTarget::Pan,
    );
    voice.fade.advance_frames(shape.frames as u32);
    voice.seek_ramp.advance_frames(shape.frames as u32);
    for frame in 0..shape.frames {
        pan_at(
            &voice.pan_automation,
            voice.pan,
            pan_modulated.then_some(&mut voice.modulators),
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
    let pan_modulated = has_modulation(
        voice,
        acacia_audio_voice::voice::modulation::ModulationTarget::Pan,
    );
    let speaker_output = scratch
        .speaker_output
        .as_ref()
        .filter(|layout| layout.channels == shape.channels);
    let mono_source = voice.mix_matrix.is_none() && voice.mix_input_channels() == 1;
    let mono_normalizer = if mono_source {
        speaker_output.map_or(1.0, |layout| {
            layout.mono_normalizer(voice.default_mix_matrix.as_deref(), shape.channels)
        })
    } else {
        1.0
    };
    if let Some(ambisonic) = &mut voice.ambisonic {
        ambisonic.filter(
            &mut scratch.channel_matched,
            shape.channels,
            shape.sample_rate,
            voice.spatial.as_ref(),
        );
    }
    if let Some(spatial) = voice.spatial.as_ref().filter(|_| voice.ambisonic.is_none()) {
        let routed = voice.paths.listeners(listener);
        let mix = routed
            .as_ref()
            .unwrap_or(listener)
            .select(voice.listeners, spatial.position);
        let gains = spatial_state.configure(
            spatial,
            &mix,
            &voice.paths.occlusion(&voice.listener_occlusion),
            shape.sample_rate,
            voice.spatializer.as_deref_mut(),
        );
        let panning = spatial_state.uses_speaker_panning(voice.spatializer.as_deref());
        let mut speaker_gains = [[0.0; 18]; 8];
        if shape.stereo_pair.is_none()
            && panning
            && let Some(layout) = speaker_output
        {
            for (index, _, _) in mix.iter() {
                speaker_gains[index] = layout
                    .panner
                    .gains(spatial_state.listeners[index].direction);
            }
        }
        for frame in 0..shape.frames {
            let pan = pan_at(
                &voice.pan_automation,
                voice.pan,
                pan_modulated.then_some(&mut voice.modulators),
                shape,
                &scratch.sidechain_inputs,
                frame,
            );
            let gain = voice.fade.advance() * voice.seek_ramp.advance();
            let start = frame * shape.channels;
            scratch.processed[start..start + shape.channels].fill(0.0);
            for (index, _, _) in mix.iter() {
                let state = &mut spatial_state.listeners[index];
                let gain = gain * gains[index];
                if let Some([left, right]) = shape.stereo_pair {
                    let (pan_left, pan_right) = pan_balance_gains(pan);
                    let input = std::array::from_fn(|channel| {
                        state.filter_sample(
                            scratch
                                .channel_matched
                                .get(start + [left, right][channel])
                                .copied()
                                .unwrap_or(0.0),
                            channel,
                        )
                    });
                    let stereo = match voice.spatializer.as_deref_mut() {
                        Some(custom) => custom.renderer_mut(index),
                        None => state.renderer.as_mut(),
                    }
                    .process(input);
                    scratch.processed[start + left] += stereo[0] * gain * pan_left;
                    scratch.processed[start + right] += stereo[1] * gain * pan_right;
                } else if let Some(layout) = speaker_output {
                    let input = &scratch.channel_matched[start..start + shape.channels];
                    let output = &mut scratch.processed[start..start + shape.channels];
                    if panning {
                        let mono = state.filter_sample(layout.mono(input) * mono_normalizer, 0);
                        for (channel, sample) in output.iter_mut().enumerate() {
                            *sample += mono
                                * speaker_gains[index][channel]
                                * gain
                                * layout.pan_gain(channel, pan);
                        }
                    } else {
                        let mut input = if mono_source {
                            [layout.mono(input) * mono_normalizer; 2]
                        } else {
                            layout.stereo(input)
                        };
                        for (ear, sample) in input.iter_mut().enumerate() {
                            *sample = state.filter_sample(*sample, ear);
                        }
                        let stereo = match voice.spatializer.as_deref_mut() {
                            Some(custom) => custom.renderer_mut(index),
                            None => state.renderer.as_mut(),
                        }
                        .process(input);
                        let (left, right) = pan_balance_gains(pan);
                        layout.add_stereo(output, [stereo[0] * left, stereo[1] * right], gain);
                    }
                    if let Some(lfe) = layout.lfe {
                        output[lfe] += state.filter_sample(input[lfe], 2) * gain;
                    }
                } else {
                    for channel in 0..shape.channels {
                        let input = scratch
                            .channel_matched
                            .get(start + channel)
                            .copied()
                            .unwrap_or(0.0);
                        scratch.processed[start + channel] +=
                            state.filter_sample(input, channel) * gain;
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
                pan_modulated.then_some(&mut voice.modulators),
                shape,
                &scratch.sidechain_inputs,
                frame,
            );
            let (left_gain, right_gain) = if voice.mix_matrix.is_some() || voice.ambisonic.is_some()
            {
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
        let mut last_pan = f32::NAN;
        let mut panned = [0.0; 18];
        for frame in 0..shape.frames {
            let pan = pan_at(
                &voice.pan_automation,
                voice.pan,
                pan_modulated.then_some(&mut voice.modulators),
                shape,
                &scratch.sidechain_inputs,
                frame,
            );
            let gain = voice.fade.advance() * voice.seek_ramp.advance();
            let start = frame * shape.channels;
            let input = &scratch.channel_matched[start..start + shape.channels];
            let output = &mut scratch.processed[start..start + shape.channels];
            if let Some(layout) = speaker_output {
                if mono_source {
                    if pan != last_pan {
                        let angle = pan * std::f32::consts::FRAC_PI_2;
                        panned =
                            layout
                                .panner
                                .gains(glam::Vec3::new(angle.sin(), 0.0, angle.cos()));
                        last_pan = pan;
                    }
                    let mono = layout.mono(input) * mono_normalizer;
                    for (channel, sample) in output.iter_mut().enumerate() {
                        *sample = mono * gain * panned[channel];
                    }
                    if let Some(lfe) = layout.lfe {
                        output[lfe] = input[lfe] * gain;
                    }
                } else {
                    for (channel, sample) in output.iter_mut().enumerate() {
                        *sample = input[channel] * gain * layout.pan_gain(channel, pan);
                    }
                }
            } else {
                for (input, output) in input.iter().zip(output) {
                    *output = input * gain;
                }
            }
        }
    }
    apply_fader(voice, shape, scratch);
}

fn pan_at(
    curve: &acacia_audio_clock::AutomationCurve,
    base: f32,
    modulators: Option<&mut acacia_audio_voice::voice::effect_modulation::Modulators>,
    shape: RenderCallbackShape,
    inputs: &acacia_audio_voice::voice::sidechain::SidechainInputs,
    frame: usize,
) -> f32 {
    let base = curve
        .value_at(shape.dsp_sample.saturating_add(frame as u64))
        .unwrap_or(base);
    let Some(modulators) = modulators else {
        return base.clamp(-1.0, 1.0);
    };
    acacia_audio_voice::voice::modulation::evaluate(
        modulators,
        acacia_audio_voice::voice::modulation::ModulationTarget::Pan,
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
    let volume_modulated = has_modulation(
        voice,
        acacia_audio_voice::voice::modulation::ModulationTarget::Volume,
    );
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
        let volume = if volume_modulated {
            acacia_audio_voice::voice::modulation::evaluate(
                &mut voice.modulators,
                acacia_audio_voice::voice::modulation::ModulationTarget::Volume,
                base,
                shape.sample_rate,
                &scratch.sidechain_inputs,
                index,
            )
        } else {
            base
        }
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

fn has_modulation(
    voice: &ActiveVoice,
    target: acacia_audio_voice::voice::modulation::ModulationTarget,
) -> bool {
    voice
        .modulators
        .iter()
        .flatten()
        .any(|modulator| modulator.target() == target)
}
