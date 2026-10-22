use gilrs::ff::{BaseEffect, Repeat};

pub(super) struct RumbleRequest<K> {
    pub(super) pad: K,
    pub(super) motors: [BaseEffect; 2],
    pub(super) repeat: Repeat,
}

pub(super) fn rumble_request<K: Copy + Eq + std::hash::Hash>(
    pads: &super::Pads<K>,
    device: crate::DeviceId,
    low: f32,
    high: f32,
    duration_secs: f32,
) -> Option<RumbleRequest<K>> {
    use gilrs::ff::{BaseEffectType, Replay, Ticks};
    let pad = pads
        .ids
        .iter()
        .find_map(|(pad, id)| (*id == device).then_some(*pad))?;
    if !low.is_finite() || !high.is_finite() || !duration_secs.is_finite() || duration_secs <= 0.0 {
        return None;
    }
    let low = low.clamp(0.0, 1.0);
    let high = high.clamp(0.0, 1.0);
    if low == 0.0 && high == 0.0 {
        return None;
    }
    let milliseconds = (f64::from(duration_secs) * 1000.0)
        .ceil()
        .clamp(1.0, f64::from(u32::MAX - 49)) as u32;
    let play_for = Ticks::from_ms(milliseconds);
    let motor = |kind| BaseEffect {
        kind,
        scheduling: Replay {
            play_for,
            ..Default::default()
        },
        ..Default::default()
    };
    Some(RumbleRequest {
        pad,
        motors: [
            motor(BaseEffectType::Strong {
                magnitude: (low * f32::from(u16::MAX)) as u16,
            }),
            motor(BaseEffectType::Weak {
                magnitude: (high * f32::from(u16::MAX)) as u16,
            }),
        ],
        repeat: Repeat::For(play_for),
    })
}

#[cfg(test)]
#[path = "../tests/provider_gilrs/haptics.rs"]
mod tests;
