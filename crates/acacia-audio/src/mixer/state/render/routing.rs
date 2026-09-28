use super::{ActiveVoice, Bus, RenderCallbackShape, RenderScratch};
use crate::mixer::compensation::{LatencyCompensation, MixBuffers};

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
    let primary = buses
        .iter()
        .position(|bus| bus.id == voice.bus)
        .unwrap_or(0);
    for route in 0..=voice.sends.len() {
        let (bus, source, gain) = if route == 0 {
            (primary, &scratch.processed, 1.0)
        } else {
            let Some(send) = voice.sends[route - 1] else {
                continue;
            };
            let Some(bus) = buses.iter().position(|bus| bus.id == send.bus) else {
                continue;
            };
            let source = match send.tap {
                crate::SendTap::PreFader => &scratch.pre_fader,
                crate::SendTap::PostFader => &scratch.processed,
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
                let gain = gain * gains[route - 1];
                scratch
                    .send_buffer
                    .extend(frame.iter().map(|sample| sample * gain));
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
    for (slot, modulator) in voice
        .modulators
        .iter_mut()
        .enumerate()
        .filter_map(|(slot, m)| m.as_mut().map(|m| (slot, m)))
    {
        let crate::ModulationTarget::SendLevel { bus, tap } = modulator.target() else {
            continue;
        };
        let route = voice
            .sends
            .iter()
            .position(|send| send.is_some_and(|send| send.bus == bus && send.tap == tap));
        if let Some(route) = route {
            if scratch.send_gains.is_empty() {
                scratch
                    .send_gains
                    .resize(shape.frames, [1.0; crate::voice::routing::MAX_VOICE_SENDS]);
            }
            scratch.send_modulated[route] = true;
            for (frame, gains) in scratch.send_gains.iter_mut().enumerate() {
                gains[route] *= modulator.next(
                    shape.sample_rate,
                    scratch.sidechain_inputs.level(slot, frame),
                );
            }
        } else {
            for frame in 0..shape.frames {
                modulator.next(
                    shape.sample_rate,
                    scratch.sidechain_inputs.level(slot, frame),
                );
            }
        }
    }
    for (route, curve) in voice.send_automation.iter().enumerate() {
        if voice.sends[route].is_none() || curve.bounds().is_none() {
            continue;
        }
        if scratch.send_gains.is_empty() {
            scratch
                .send_gains
                .resize(shape.frames, [1.0; crate::voice::routing::MAX_VOICE_SENDS]);
        }
        scratch.send_modulated[route] = true;
        for (frame, gains) in scratch.send_gains.iter_mut().enumerate() {
            gains[route] *= curve
                .value_at(shape.dsp_sample.saturating_add(frame as u64))
                .unwrap_or(1.0);
        }
    }
}
