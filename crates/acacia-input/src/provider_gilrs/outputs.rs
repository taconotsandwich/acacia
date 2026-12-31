//! A pad's outputs beyond its two rumble motors: the motors in its triggers,
//! its adaptive trigger effects and its light bar.

use crate::control_path::InputDeviceId;
use crate::hash::HashMap;
use crate::types::{GamepadTrigger, InputTriggerEffect};
use acacia_core::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PadOutputKind {
    TriggerMotors,
    TriggerEffects,
    LightBar,
}

impl PadOutputKind {
    fn name(self) -> &'static str {
        match self {
            Self::TriggerMotors => "trigger motors",
            Self::TriggerEffects => "adaptive trigger effects",
            Self::LightBar => "a light bar",
        }
    }
}

/// A pad the provider registered or dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PadChange {
    /// The pad came, with its USB vendor and product id when it reports them.
    Connected {
        device: InputDeviceId,
        ids: Option<(u16, u16)>,
    },
    Disconnected(InputDeviceId),
}

/// What writes the outputs gilrs has no call for. Each setter returns whether
/// the device has the output; a device that lacks it is left alone.
pub(super) trait PadOutputBackend: Send + Sync {
    fn connect(&mut self, device: InputDeviceId, vendor: u16, product: u16);
    fn disconnect(&mut self, device: InputDeviceId);
    fn set_trigger_effect(
        &mut self,
        device: InputDeviceId,
        trigger: GamepadTrigger,
        effect: InputTriggerEffect,
    ) -> bool;
    fn set_light_bar_color(&mut self, device: InputDeviceId, color: Color) -> bool;
    /// Turns the device's trigger effects off.
    fn stop(&mut self, device: InputDeviceId);
}

/// Routes output requests to the backend, when the build has one, and says
/// once per pad and output that the pad lacks it. No request fails.
pub(super) struct PadOutputs {
    backend: Option<Box<dyn PadOutputBackend>>,
    /// The outputs each pad was found to lack, a bit per `PadOutputKind`.
    reported: HashMap<InputDeviceId, u8>,
}

impl PadOutputs {
    pub(super) fn new(backend: Option<Box<dyn PadOutputBackend>>) -> Self {
        Self {
            backend,
            reported: HashMap::default(),
        }
    }

    pub(super) fn pad_changed(&mut self, change: PadChange) {
        match change {
            PadChange::Connected { device, ids } => {
                if let (Some(backend), Some((vendor, product))) = (&mut self.backend, ids) {
                    backend.connect(device, vendor, product);
                }
            }
            PadChange::Disconnected(device) => {
                self.reported.remove(&device);
                if let Some(backend) = &mut self.backend {
                    backend.disconnect(device);
                }
            }
        }
    }

    /// No backend drives trigger motors, so every pad lacks them.
    pub(super) fn set_trigger_haptics(&mut self, device: InputDeviceId) {
        self.report_unsupported(device, PadOutputKind::TriggerMotors);
    }

    pub(super) fn set_trigger_effect(
        &mut self,
        device: InputDeviceId,
        trigger: GamepadTrigger,
        effect: InputTriggerEffect,
    ) {
        let supported = self
            .backend
            .as_mut()
            .is_some_and(|backend| backend.set_trigger_effect(device, trigger, effect));
        if !supported {
            self.report_unsupported(device, PadOutputKind::TriggerEffects);
        }
    }

    pub(super) fn set_light_bar_color(&mut self, device: InputDeviceId, color: Color) {
        let supported = self
            .backend
            .as_mut()
            .is_some_and(|backend| backend.set_light_bar_color(device, color));
        if !supported {
            self.report_unsupported(device, PadOutputKind::LightBar);
        }
    }

    pub(super) fn stop(&mut self, device: InputDeviceId) {
        if let Some(backend) = &mut self.backend {
            backend.stop(device);
        }
    }

    /// Notes that `device` lacks `kind` and warns the first time. Returns
    /// whether this was the first time.
    fn report_unsupported(&mut self, device: InputDeviceId, kind: PadOutputKind) -> bool {
        let reported = self.reported.entry(device).or_default();
        let bit = 1 << kind as u8;
        let first = *reported & bit == 0;
        *reported |= bit;
        if first {
            tracing::warn!(
                device = device.0,
                "gamepad output not supported: this pad has no {} this build can drive; the request is ignored",
                kind.name()
            );
        }
        first
    }
}

#[cfg(test)]
#[path = "../tests/provider_gilrs/outputs.rs"]
mod tests;
