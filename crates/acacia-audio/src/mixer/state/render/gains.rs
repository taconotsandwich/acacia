use super::*;
use crate::spatial::voice::SpatialVoiceState;

pub(super) fn apply_voice_gains(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerState,
    scratch: &mut RenderScratch,
    spatial_state: &mut SpatialVoiceState,
) {
    if let Some(spatial) = &voice.spatial {
        spatial_state.configure(
            spatial,
            listener,
            shape.sample_rate,
            voice.spatializer.as_mut(),
        );
        let renderer = voice
            .spatializer
            .as_mut()
            .unwrap_or(&mut spatial_state.renderer);
        let toward_listener = listener.position - spatial.position;
        let attenuation = spatial.attenuation_model.evaluate(
            toward_listener.length(),
            spatial.min_distance,
            spatial.max_distance,
        ) * spatial.cone.map_or(1.0, |cone| cone.gain(toward_listener));
        let (pan_left, pan_right) = pan_balance_gains(voice.pan);
        for frame in 0..shape.frames {
            let gain = attenuation * voice.fade.advance() * voice.seek_ramp.advance();
            let start = frame * shape.channels;
            if shape.channels == 2 {
                let input = std::array::from_fn(|channel| {
                    spatial_state.filter.process(
                        scratch
                            .channel_matched
                            .get(start + channel)
                            .copied()
                            .unwrap_or(0.0),
                        channel,
                    )
                });
                let stereo = renderer.process(input);
                scratch.processed[start] = stereo[0] * gain * pan_left;
                scratch.processed[start + 1] = stereo[1] * gain * pan_right;
            } else {
                for channel in 0..shape.channels {
                    let input = scratch
                        .channel_matched
                        .get(start + channel)
                        .copied()
                        .unwrap_or(0.0);
                    scratch.processed[start + channel] =
                        spatial_state.filter.process(input, channel) * gain;
                }
            }
        }
        apply_fader(voice, shape, scratch);
        return;
    }

    if shape.channels == 2 {
        let (left_gain, right_gain) = constant_power_pan(voice.pan * std::f32::consts::FRAC_PI_2);
        for frame in 0..shape.frames {
            let gain = voice.fade.advance() * voice.seek_ramp.advance();
            scratch.processed[frame * 2] = scratch
                .channel_matched
                .get(frame * 2)
                .copied()
                .unwrap_or(0.0)
                * gain
                * left_gain;
            scratch.processed[frame * 2 + 1] = scratch
                .channel_matched
                .get(frame * 2 + 1)
                .copied()
                .unwrap_or(0.0)
                * gain
                * right_gain;
        }
    } else {
        for frame in 0..shape.frames {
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
        let modulation: f32 = voice
            .modulators
            .iter_mut()
            .enumerate()
            .filter_map(|(slot, m)| m.as_mut().map(|m| (slot, m)))
            .filter(|(_, m)| m.target() == crate::ModulationTarget::Volume)
            .map(|(slot, m)| {
                m.next(
                    shape.sample_rate,
                    scratch.sidechain_inputs.level(slot, index),
                )
            })
            .product();
        let ducking = if shape.clock_paused {
            voice.ducking_fade.current
        } else {
            voice.advance_ducking(
                shape
                    .dsp_sample
                    .saturating_add(index as u64)
                    .saturating_add(1),
            )
        };
        let volume = modulation
            * ducking
            * voice.volume_fade.advance()
            * voice
                .fade_points
                .gain_at(shape.dsp_sample.saturating_add(index as u64));
        for sample in frame {
            *sample *= volume;
        }
    }
}
