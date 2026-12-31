use gilrs::ff::Ticks;

use super::outputs::{PadOutputBackend, PadOutputs};
use crate::control_path::InputDeviceId;
use crate::hash::HashMap;
use crate::types::{GamepadTrigger, InputTriggerEffect};
use acacia_core::Color;

/// One of a pad's two rumble motors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Motor {
    /// The low-frequency motor.
    Strong,
    /// The high-frequency motor.
    Weak,
}

struct RumbleRequest<K> {
    pad: K,
    /// The strong and the weak motor's magnitude, 0 to `u16::MAX`.
    magnitudes: [u16; 2],
    play_for: Ticks,
}

fn rumble_request<K: Copy + Eq + std::hash::Hash>(
    pads: &super::Pads<K>,
    device: InputDeviceId,
    low: f32,
    high: f32,
    duration_secs: f32,
) -> Option<RumbleRequest<K>> {
    let pad = pads.ids.iter().find_map(|(pad, id)| (*id == device).then_some(*pad))?;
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
    Some(RumbleRequest {
        pad,
        magnitudes: [(low * f32::from(u16::MAX)) as u16, (high * f32::from(u16::MAX)) as u16],
        play_for: Ticks::from_ms(milliseconds),
    })
}

/// What turns a pad's motors: gilrs, or a recorder in tests.
pub(super) trait MotorBackend<K> {
    type Effect;

    /// A stopped effect that turns one motor of `pad`, or `None` when the
    /// pad has no force feedback.
    fn create(&mut self, pad: K, motor: Motor) -> Option<Self::Effect>;

    /// Plays `effect` at `magnitude` for `play_for` from now, whether or not
    /// it plays already.
    fn play(&mut self, effect: &Self::Effect, magnitude: u16, play_for: Ticks);

    fn stop(&mut self, effect: &Self::Effect);
}

/// Everything a provider's pads put out. A pad keeps two effects, one per
/// motor, from its first rumble until it goes away, and a later rumble
/// retunes them where they play: stopping one effect to start another would
/// leave the motors still for as long as the backend takes to see the second.
pub(super) struct PadHaptics<E> {
    pub(super) effects: HashMap<InputDeviceId, [E; 2]>,
    outputs: PadOutputs,
}

impl<E> PadHaptics<E> {
    pub(super) fn new(output_backend: Option<Box<dyn PadOutputBackend>>) -> Self {
        Self {
            effects: HashMap::default(),
            outputs: PadOutputs::new(output_backend),
        }
    }

    /// Takes the pads that came or went: a pad that went loses its effects,
    /// and the outputs hear of both.
    pub(super) fn sync<K>(&mut self, motors: &mut impl MotorBackend<K, Effect = E>, pads: &mut super::Pads<K>) {
        for change in pads.changes.drain(..) {
            self.outputs.pad_changed(change);
        }
        self.effects.retain(|device, effects| {
            let kept = pads.models.contains_key(device);
            if !kept {
                for effect in effects.iter() {
                    motors.stop(effect);
                }
            }
            kept
        });
    }

    /// Rumbles the motors of `device`; a request that asks for no motion
    /// stops them.
    pub(super) fn set_motors<K: Copy + Eq + std::hash::Hash>(
        &mut self,
        motors: &mut impl MotorBackend<K, Effect = E>,
        pads: &super::Pads<K>,
        device: InputDeviceId,
        (low, high): (f32, f32),
        duration_secs: f32,
    ) {
        let Some(request) = rumble_request(pads, device, low, high, duration_secs) else {
            self.stop_motors(motors, device);
            return;
        };
        if !self.effects.contains_key(&device) {
            let strong = motors.create(request.pad, Motor::Strong);
            let weak = motors.create(request.pad, Motor::Weak);
            let (Some(strong), Some(weak)) = (strong, weak) else {
                return;
            };
            self.effects.insert(device, [strong, weak]);
        }
        for (effect, magnitude) in self.effects[&device].iter().zip(request.magnitudes) {
            motors.play(effect, magnitude, request.play_for);
        }
    }

    fn stop_motors<K>(&mut self, motors: &mut impl MotorBackend<K, Effect = E>, device: InputDeviceId) {
        for effect in self.effects.get(&device).into_iter().flatten() {
            motors.stop(effect);
        }
    }

    /// Stops the motors of `device` and turns its trigger effects off.
    pub(super) fn stop<K>(&mut self, motors: &mut impl MotorBackend<K, Effect = E>, device: InputDeviceId) {
        self.stop_motors(motors, device);
        self.outputs.stop(device);
    }

    pub(super) fn set_trigger_haptics(&mut self, device: InputDeviceId) {
        self.outputs.set_trigger_haptics(device);
    }

    pub(super) fn set_trigger_effect(
        &mut self,
        device: InputDeviceId,
        trigger: GamepadTrigger,
        effect: InputTriggerEffect,
    ) {
        self.outputs.set_trigger_effect(device, trigger, effect);
    }

    pub(super) fn set_light_bar_color(&mut self, device: InputDeviceId, color: Color) {
        self.outputs.set_light_bar_color(device, color);
    }
}

/// gilrs as the motors' backend. Each effect holds one base effect of
/// magnitude 1, and the effect's gain carries the magnitude, the one part of
/// a playing gilrs effect that can change.
pub(super) struct GilrsMotors<'a>(pub(super) &'a mut gilrs::Gilrs);

impl MotorBackend<gilrs::GamepadId> for GilrsMotors<'_> {
    type Effect = gilrs::ff::Effect;

    fn create(&mut self, pad: gilrs::GamepadId, motor: Motor) -> Option<gilrs::ff::Effect> {
        use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder};
        let kind = match motor {
            Motor::Strong => BaseEffectType::Strong { magnitude: 1 },
            Motor::Weak => BaseEffectType::Weak { magnitude: 1 },
        };
        EffectBuilder::new()
            .add_effect(BaseEffect {
                kind,
                ..Default::default()
            })
            .gamepads(&[pad])
            .finish(self.0)
            .ok()
    }

    fn play(&mut self, effect: &gilrs::ff::Effect, magnitude: u16, play_for: Ticks) {
        let _ = effect.set_gain(f32::from(magnitude));
        let _ = effect.set_repeat(gilrs::ff::Repeat::For(play_for));
        let _ = effect.play();
    }

    fn stop(&mut self, effect: &gilrs::ff::Effect) {
        let _ = effect.stop();
    }
}

#[cfg(test)]
#[path = "../tests/provider_gilrs/haptics.rs"]
mod tests;
