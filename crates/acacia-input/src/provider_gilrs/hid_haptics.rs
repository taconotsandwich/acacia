//! The adaptive trigger effects and light bars of DualSense and DualShock 4
//! pads, written as HID output reports beside gilrs, which reads the same
//! pads and turns their rumble motors.

mod backend;
mod report;
mod worker;

use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use self::report::{PadFamily, PadOutput};
use self::worker::{Command, Worker};
use super::outputs::{PadOutputBackend, PadOutputKind};
use crate::control_path::InputDeviceId;
use crate::hash::HashMap;
use crate::types::{GamepadTrigger, InputTriggerEffect};
use acacia_core::Color;

/// Whether a pad on Bluetooth is written to. A pad's first Bluetooth report
/// switches it to its extended input report. On Linux the kernel's driver
/// parses that report and gilrs reads the kernel's events; elsewhere gilrs
/// reads the pad through the platform's own HID parsing, which is not known
/// to follow that switch.
const BLUETOOTH_OUTPUT: bool = cfg!(target_os = "linux");

struct Pad {
    family: PadFamily,
    output: PadOutput,
}

/// The worker thread that owns the HID devices.
enum Link {
    /// No supported pad has come, so nothing runs.
    Idle,
    Open {
        commands: Sender<Command>,
        thread: Option<JoinHandle<()>>,
    },
    /// The thread could not start; requests are dropped.
    Failed,
}

/// The frame-side half: it keeps what each supported pad is set to and sends
/// the worker thread every change, so no request waits on a device.
pub(super) struct HidHaptics {
    pads: HashMap<InputDeviceId, Pad>,
    link: Link,
}

impl HidHaptics {
    pub(super) fn new() -> Self {
        Self {
            pads: HashMap::default(),
            link: Link::Idle,
        }
    }

    fn send(&mut self, command: Command) {
        if matches!(self.link, Link::Idle) {
            self.link = start_worker();
        }
        if let Link::Open { commands, .. } = &self.link {
            // A send fails only once the worker has ended, and then no pad
            // can be written anyway.
            let _ = commands.send(command);
        }
    }

    /// Applies `change` to the outputs of `device` when its family has
    /// `kind`, and sends them on when they differ. Returns whether the
    /// device has the output.
    fn change(&mut self, device: InputDeviceId, kind: PadOutputKind, change: impl FnOnce(&mut PadOutput)) -> bool {
        let Some(pad) = self.pads.get_mut(&device) else {
            return false;
        };
        if !pad.family.has(kind) {
            return false;
        }
        let before = pad.output;
        change(&mut pad.output);
        let output = pad.output;
        if output != before {
            self.send(Command::Output(device, output));
        }
        true
    }
}

fn start_worker() -> Link {
    let (commands, received) = channel();
    let spawned = std::thread::Builder::new()
        .name("acacia-hid-haptics".to_owned())
        .spawn(move || {
            let worker = Worker::new(backend::HidApiBackend::default(), BLUETOOTH_OUTPUT);
            worker::run(worker, &received);
        });
    match spawned {
        Ok(thread) => Link::Open {
            commands,
            thread: Some(thread),
        },
        Err(error) => {
            tracing::warn!("gamepad output not supported: the HID worker thread did not start: {error}");
            Link::Failed
        }
    }
}

impl PadOutputBackend for HidHaptics {
    fn connect(&mut self, device: InputDeviceId, vendor: u16, product: u16) {
        let Some(family) = PadFamily::from_ids(vendor, product) else {
            return;
        };
        self.pads.insert(
            device,
            Pad {
                family,
                output: PadOutput::default(),
            },
        );
        self.send(Command::Connect {
            device,
            family,
            vendor,
            product,
        });
    }

    fn disconnect(&mut self, device: InputDeviceId) {
        if self.pads.remove(&device).is_some() {
            self.send(Command::Disconnect(device));
        }
    }

    fn set_trigger_effect(
        &mut self,
        device: InputDeviceId,
        trigger: GamepadTrigger,
        effect: InputTriggerEffect,
    ) -> bool {
        self.change(device, PadOutputKind::TriggerEffects, |output| {
            output.triggers.get_or_insert([InputTriggerEffect::Off; 2])[trigger as usize] = effect;
        })
    }

    fn set_light_bar_color(&mut self, device: InputDeviceId, color: Color) -> bool {
        let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        let color = [channel(color.r), channel(color.g), channel(color.b)];
        self.change(device, PadOutputKind::LightBar, |output| output.light_bar = Some(color))
    }

    fn stop(&mut self, device: InputDeviceId) {
        self.change(device, PadOutputKind::TriggerEffects, |output| {
            if output.triggers.is_some() {
                output.triggers = Some([InputTriggerEffect::Off; 2]);
            }
        });
    }
}

impl Drop for HidHaptics {
    /// Ends the worker and waits for it, so that it turns the trigger
    /// effects off before the process goes on to exit.
    fn drop(&mut self) {
        if let Link::Open { commands, thread } = std::mem::replace(&mut self.link, Link::Failed) {
            drop(commands);
            if let Some(thread) = thread {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/provider_gilrs/hid_haptics/mod.rs"]
mod tests;
