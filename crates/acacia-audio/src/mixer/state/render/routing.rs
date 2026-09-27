use super::{ActiveVoice, Bus, RenderScratch};
use crate::mixer::compensation::{LatencyCompensation, MixBuffers};

pub(super) fn mix_voice_routes(
    buses: &mut [Bus],
    solo: crate::mixer::solo::SoloRouting,
    scratch: &RenderScratch,
    voice: &ActiveVoice,
    slot: usize,
    samples: usize,
    mut compensation: Option<&mut LatencyCompensation>,
) {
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
