use super::InputState;
use crate::{GamepadTrigger, InputDeviceId, InputProvider, InputTriggerEffect, InputUser, InputUserError};
use acacia_core::Color;
use acacia_curve::Curve;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InputRumbleError {
    #[error(transparent)]
    InvalidUser(#[from] InputUserError),
    #[error("rumble intensities must be finite and between zero and one")]
    InvalidIntensity,
    #[error("a rumble duration must be a finite number of seconds, zero or more")]
    InvalidDuration,
    #[error("a rumble curve needs at least one key, each at a finite time")]
    InvalidCurve,
    #[error("trigger effect positions, strengths and amplitudes must be between zero and one")]
    InvalidTriggerEffect,
    #[error("light bar colors must have red, green and blue between zero and one")]
    InvalidColor,
}

/// The game's rumble setting, for every user: whether motors, motor curves,
/// trigger motors and trigger effects reach the devices, and the fraction
/// their intensities and strengths are multiplied by.
pub(super) struct RumbleSetting {
    enabled: bool,
    strength: f32,
}

impl Default for RumbleSetting {
    fn default() -> Self {
        Self {
            enabled: true,
            strength: 1.0,
        }
    }
}

/// `effect` with its strength or amplitude multiplied by `strength`.
fn scaled_effect(effect: InputTriggerEffect, strength: f32) -> InputTriggerEffect {
    match effect {
        InputTriggerEffect::Off => InputTriggerEffect::Off,
        InputTriggerEffect::Resistance { start, strength: push } => InputTriggerEffect::Resistance {
            start,
            strength: push * strength,
        },
        InputTriggerEffect::Weapon {
            start,
            end,
            strength: push,
        } => InputTriggerEffect::Weapon {
            start,
            end,
            strength: push * strength,
        },
        InputTriggerEffect::Vibration {
            start,
            amplitude,
            frequency,
        } => InputTriggerEffect::Vibration {
            start,
            amplitude: amplitude * strength,
            frequency,
        },
    }
}

/// The motor curves one user's devices play, timed in seconds from when they
/// started.
pub(super) struct RumbleCurves {
    user: InputUser,
    low: Curve<f32>,
    high: Curve<f32>,
    elapsed: f32,
}

impl RumbleCurves {
    /// When the later of the two curves reaches its last key.
    fn end(&self) -> f32 {
        self.low.duration().max(self.high.duration())
    }

    /// Both curves' values at the elapsed time, held within the motors'
    /// range where a spline overshoots its keys.
    fn intensities(&self) -> (f32, f32) {
        let motor = |curve: &Curve<f32>| curve.sample(self.elapsed).clamp(0.0, 1.0);
        (motor(&self.low), motor(&self.high))
    }
}

fn unit(value: f32) -> bool {
    (0.0..=1.0).contains(&value)
}

/// Whether every position, strength and amplitude of `effect` is within 0 to
/// 1, a weapon's end is after its start, and a vibration's frequency is a
/// finite number above zero.
fn effect_fits(effect: InputTriggerEffect) -> bool {
    match effect {
        InputTriggerEffect::Off => true,
        InputTriggerEffect::Resistance { start, strength } => unit(start) && unit(strength),
        InputTriggerEffect::Weapon { start, end, strength } => {
            unit(start) && unit(end) && start < end && unit(strength)
        }
        InputTriggerEffect::Vibration {
            start,
            amplitude,
            frequency,
        } => unit(start) && unit(amplitude) && frequency.is_finite() && frequency > 0.0,
    }
}

fn check_duration(seconds: f64) -> Result<(), InputRumbleError> {
    if seconds.is_finite() && seconds >= 0.0 {
        Ok(())
    } else {
        Err(InputRumbleError::InvalidDuration)
    }
}

fn check_curve(curve: &Curve<f32>) -> Result<(), InputRumbleError> {
    if curve.is_empty() || curve.keyframes().any(|key| !key.time.is_finite()) {
        return Err(InputRumbleError::InvalidCurve);
    }
    if !curve.keyframes().all(|key| unit(key.value)) {
        return Err(InputRumbleError::InvalidIntensity);
    }
    Ok(())
}

impl InputState {
    fn haptic_devices(&self, user: InputUser) -> Result<Vec<InputDeviceId>, InputUserError> {
        Ok(self.user(user)?.paired_devices().collect())
    }

    /// The devices of `user` that rumble reaches: none while it is off.
    fn rumble_devices(&self, user: InputUser) -> Result<Vec<InputDeviceId>, InputUserError> {
        let mut devices = self.haptic_devices(user)?;
        if !self.rumble.enabled {
            devices.clear();
        }
        Ok(devices)
    }

    pub fn rumble_enabled(&self) -> bool {
        self.rumble.enabled
    }

    /// Turns rumble on or off for every user; off stops every haptic output
    /// of every held device and ends every motor curve.
    pub fn set_rumble_enabled(&mut self, enabled: bool) {
        self.rumble.enabled = enabled;
        if !enabled {
            self.stop_all_haptics();
        }
    }

    pub fn rumble_strength(&self) -> f32 {
        self.rumble.strength
    }

    /// Sets the fraction, 0 to 1, that later motor, trigger motor and trigger
    /// effect calls and the playing motor curves' samples are multiplied by.
    pub fn set_rumble_strength(&mut self, strength: f32) -> Result<(), InputRumbleError> {
        if !unit(strength) {
            return Err(InputRumbleError::InvalidIntensity);
        }
        self.rumble.strength = strength;
        Ok(())
    }

    /// Stops every haptic output of every device a user holds and ends every
    /// motor curve.
    pub(super) fn stop_all_haptics(&mut self) {
        let devices = self
            .users
            .iter()
            .flat_map(|(_, state)| state.paired_devices())
            .collect::<Vec<_>>();
        for device in devices {
            self.providers.stop_haptics(device);
        }
        self.playing_curves.clear();
    }

    /// Rumbles the low- and high-frequency motors of every device `user`
    /// holds for `duration` seconds, ending any motor curves the user plays.
    pub fn rumble(&mut self, user: InputUser, low: f32, high: f32, duration: f64) -> Result<(), InputRumbleError> {
        let devices = self.rumble_devices(user)?;
        if !unit(low) || !unit(high) {
            return Err(InputRumbleError::InvalidIntensity);
        }
        check_duration(duration)?;
        self.end_rumble_curves(user);
        let strength = self.rumble.strength;
        for device in devices {
            self.providers
                .set_haptics(device, low * strength, high * strength, duration as f32);
        }
        Ok(())
    }

    /// Stops every haptic output of every device `user` holds: motors,
    /// motor curves, trigger motors, trigger effects and light bar.
    pub fn stop_rumble(&mut self, user: InputUser) -> Result<(), InputUserError> {
        let devices = self.haptic_devices(user)?;
        self.end_rumble_curves(user);
        for device in devices {
            self.providers.stop_haptics(device);
        }
        Ok(())
    }

    /// Rumbles the motors in the triggers of every device `user` holds, for
    /// `duration` seconds.
    pub fn rumble_triggers(
        &mut self,
        user: InputUser,
        left: f32,
        right: f32,
        duration: f64,
    ) -> Result<(), InputRumbleError> {
        let devices = self.rumble_devices(user)?;
        if !unit(left) || !unit(right) {
            return Err(InputRumbleError::InvalidIntensity);
        }
        check_duration(duration)?;
        let strength = self.rumble.strength;
        for device in devices {
            self.providers
                .set_trigger_haptics(device, left * strength, right * strength, duration as f32);
        }
        Ok(())
    }

    /// Plays `low` and `high` on the low- and high-frequency motors of every
    /// device `user` holds, each curve's time in seconds from now, until
    /// both reach their last key. A later rumble or stop ends them; while
    /// rumble is off they do not play.
    pub fn rumble_curves(
        &mut self,
        user: InputUser,
        low: &Curve<f32>,
        high: &Curve<f32>,
    ) -> Result<(), InputRumbleError> {
        self.user(user)?;
        check_curve(low)?;
        check_curve(high)?;
        self.end_rumble_curves(user);
        let curves = RumbleCurves {
            user,
            low: low.clone(),
            high: high.clone(),
            elapsed: 0.0,
        };
        if self.rumble.enabled && self.send_rumble_curves(&curves) {
            self.playing_curves.push(curves);
        }
        Ok(())
    }

    /// Sets how one trigger of every device `user` holds pushes back.
    pub fn set_trigger_effect(
        &mut self,
        user: InputUser,
        trigger: GamepadTrigger,
        effect: InputTriggerEffect,
    ) -> Result<(), InputRumbleError> {
        let devices = self.rumble_devices(user)?;
        if !effect_fits(effect) {
            return Err(InputRumbleError::InvalidTriggerEffect);
        }
        let effect = scaled_effect(effect, self.rumble.strength);
        for device in devices {
            self.providers.set_trigger_effect(device, trigger, effect);
        }
        Ok(())
    }

    /// Lights the light bar of every device `user` holds; alpha is ignored.
    pub fn set_light_bar_color(&mut self, user: InputUser, color: Color) -> Result<(), InputRumbleError> {
        let devices = self.haptic_devices(user)?;
        if !unit(color.r) || !unit(color.g) || !unit(color.b) {
            return Err(InputRumbleError::InvalidColor);
        }
        for device in devices {
            self.providers.set_light_bar_color(device, color);
        }
        Ok(())
    }

    /// Ends the motor curves `user` plays, leaving the motors as they are.
    pub(super) fn end_rumble_curves(&mut self, user: InputUser) {
        self.playing_curves.retain(|curves| curves.user != user);
    }

    /// Advances every playing motor curve by `delta` seconds and sends each
    /// held device the curves' values, for the time left; a pair of curves
    /// past its end stops the motors and is dropped.
    pub(super) fn play_rumble_curves(&mut self, delta: f64) {
        let mut playing = std::mem::take(&mut self.playing_curves);
        playing.retain_mut(|curves| {
            curves.elapsed += delta as f32;
            self.send_rumble_curves(curves)
        });
        self.playing_curves = playing;
    }

    /// Sends the devices of the curves' user their values at the elapsed
    /// time, or stops their motors once the curves have ended. Returns
    /// whether the curves still play.
    fn send_rumble_curves(&mut self, curves: &RumbleCurves) -> bool {
        let Ok(devices) = self.haptic_devices(curves.user) else {
            return false;
        };
        let left = curves.end() - curves.elapsed;
        let (low, high) = curves.intensities();
        let strength = self.rumble.strength;
        for device in devices {
            if left > 0.0 {
                self.providers
                    .set_haptics(device, low * strength, high * strength, left);
            } else {
                self.providers.stop_haptics(device);
            }
        }
        left > 0.0
    }
}
