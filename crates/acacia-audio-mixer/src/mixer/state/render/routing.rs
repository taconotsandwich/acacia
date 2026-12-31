use super::{ActiveVoice, Bus, RenderCallbackShape, RenderScratch};

use crate::mixer::compensation::{LatencyCompensation, MixBuffers};
use acacia_audio_voice::voice::modulation::ModulationCombinationInternal;

pub(super) fn mix_voice_routes(
    buses: &mut [Bus],
    solo: crate::mixer::solo::SoloRouting,
    scratch: &mut RenderScratch,
    voice: &ActiveVoice,
    slot: usize,
    shape: RenderCallbackShape,
    mut compensation: Option<&mut LatencyCompensation>,
) {
    let samples = shape.sample_count;
    let primary = buses.iter().position(|bus| bus.id == voice.bus).unwrap_or(0);
    for route in 0..=super::super::reverb_zones::MAX_ROUTE_SENDS {
        let (bus, source, gain) = if route == 0 {
            (primary, &scratch.processed, 1.0)
        } else {
            let Some(send) = voice.route_send(route - 1) else {
                continue;
            };
            let Some(bus) = buses.iter().position(|bus| bus.id == send.bus) else {
                continue;
            };
            let source = match send.tap {
                acacia_audio_clock::AudioSendTap::PreFader => &scratch.pre_fader,
                acacia_audio_clock::AudioSendTap::PostFader => &scratch.processed,
            };
            (bus, source, send.level)
        };
        if !solo.voice_route(primary, bus) {
            if let Some(compensation) = compensation.as_deref_mut() {
                compensation.skip_voice(slot, route);
            }
            continue;
        }
        let output = &mut buses[bus].mix_buffer[..samples];
        let source = &source[..samples];
        let (source, gain) = if route != 0 && scratch.send_modulated[route - 1] {
            scratch.send_buffer.clear();
            for (frame, gains) in source.chunks_exact(shape.channels).zip(&scratch.send_gains) {
                let gain = gains[route - 1];
                scratch.send_buffer.extend(frame.iter().map(|sample| sample * gain));
            }
            (&scratch.send_buffer[..], 1.0)
        } else {
            (source, gain)
        };
        if let Some(compensation) = compensation.as_deref_mut() {
            compensation.mix_voice(
                slot,
                route,
                voice,
                bus,
                MixBuffers {
                    input: source,
                    output,
                    gain,
                },
            );
        } else {
            for (output, source) in output.iter_mut().zip(source) {
                *output += source * gain;
            }
        }
    }
}

pub(super) fn prepare_send_modulation(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    scratch: &mut RenderScratch,
) {
    if voice.modulators.iter().flatten().any(|m| {
        matches!(
            m.target(),
            acacia_audio_voice::voice::modulation::AudioModulationTarget::SendLevel { .. }
        )
    }) || voice.send_automation.iter().any(|curve| curve.bounds().is_some())
    {
        scratch
            .send_gains
            .resize(shape.frames, [0.0; super::super::reverb_zones::MAX_ROUTE_SENDS]);
        for (route, send) in voice.sends.iter().enumerate() {
            let Some(send) = send else { continue };
            scratch.send_modulated[route] = true;
            for (frame, gains) in scratch.send_gains.iter_mut().enumerate() {
                gains[route] = (f64::from(send.level)
                    * f64::from(
                        voice.send_automation[route]
                            .value_at(shape.dsp_sample.saturating_add(frame as u64))
                            .unwrap_or(1.0),
                    ))
                .clamp(0.0, f64::from(f32::MAX)) as f32;
            }
        }
    }
    for (slot, modulator) in voice
        .modulators
        .iter_mut()
        .enumerate()
        .filter_map(|(slot, m)| m.as_mut().map(|m| (slot, m)))
    {
        let acacia_audio_voice::voice::modulation::AudioModulationTarget::SendLevel { bus, pre_fader } =
            modulator.target()
        else {
            continue;
        };
        let route = voice.sends.iter().position(|send| {
            send.is_some_and(|send| {
                send.bus == bus && (send.tap == acacia_audio_clock::AudioSendTap::PreFader) == pre_fader
            })
        });
        for frame in 0..shape.frames {
            let value = modulator.next(shape.sample_rate, scratch.sidechain_inputs.level(slot, frame));
            if let Some(route) = route {
                scratch.send_gains[frame][route] = modulator
                    .combination()
                    .apply(f64::from(scratch.send_gains[frame][route]), f64::from(value))
                    as f32;
            }
        }
    }
    for gains in &mut scratch.send_gains {
        for gain in gains {
            *gain = gain.max(0.0);
        }
    }
    voice.prepare_reverb_gains(shape.frames, scratch);
}
