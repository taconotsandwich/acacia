//! The side of the HID outputs that does the blocking work: finding a pad's
//! HID interface, opening it and writing its reports. It runs on its own
//! thread, since a write can wait on the device.

use std::ffi::CString;
use std::sync::mpsc::Receiver;

use super::report::{PadFamily, PadOutput, Transport, output_report};
use crate::control_path::InputDeviceId;
use crate::types::InputTriggerEffect;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Command {
    /// A pad of `family` with these USB ids came.
    Connect {
        device: InputDeviceId,
        family: PadFamily,
        vendor: u16,
        product: u16,
    },
    Disconnect(InputDeviceId),
    /// The outputs the pad is to have from now on.
    Output(InputDeviceId, PadOutput),
}

/// One HID interface of an attached device, as the platform lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HidInterface {
    pub(super) path: CString,
    pub(super) usage_page: u16,
    pub(super) usage: u16,
    pub(super) transport: Option<Transport>,
}

const GENERIC_DESKTOP_PAGE: u16 = 0x01;
const GAMEPAD_USAGE: u16 = 0x05;

impl HidInterface {
    /// Whether the interface is the device's gamepad, the only one a report
    /// goes to.
    fn is_gamepad(&self) -> bool {
        self.usage_page == GENERIC_DESKTOP_PAGE && self.usage == GAMEPAD_USAGE
    }
}

/// The platform's HID devices.
pub(super) trait HidBackend {
    type Handle: HidHandle;

    /// The interfaces of the attached devices with these USB ids, in the
    /// platform's order.
    fn interfaces(&mut self, vendor: u16, product: u16) -> Vec<HidInterface>;

    /// Opens the interface for writing, sharing it with whoever else reads
    /// the device. `None` when the platform refuses, as it does while another
    /// program holds the device for itself.
    fn open(&mut self, interface: &HidInterface) -> Option<Self::Handle>;
}

pub(super) trait HidHandle {
    /// Writes one report. `false` when the device took none of it, as when
    /// it went away.
    fn write(&mut self, report: &[u8]) -> bool;
}

struct WorkerPad<H> {
    device: InputDeviceId,
    family: PadFamily,
    path: CString,
    /// The open interface; `None` once it could not be opened or a write to
    /// it failed.
    link: Option<(H, Transport)>,
    sequence: u8,
    wanted: PadOutput,
    sent: PadOutput,
}

/// Holds the open pads and writes each one a report when what it is wanted
/// to show differs from what it was last sent.
pub(super) struct Worker<B: HidBackend> {
    backend: B,
    /// Whether a pad on Bluetooth is written to. Its first report switches
    /// the pad to its extended input report, which only a reader that parses
    /// that report survives.
    bluetooth: bool,
    pads: Vec<WorkerPad<B::Handle>>,
}

impl<B: HidBackend> Worker<B> {
    pub(super) fn new(backend: B, bluetooth: bool) -> Self {
        Self {
            backend,
            bluetooth,
            pads: Vec::new(),
        }
    }

    pub(super) fn apply(&mut self, command: Command) {
        match command {
            Command::Connect {
                device,
                family,
                vendor,
                product,
            } => self.connect(device, family, vendor, product),
            Command::Disconnect(device) => self.pads.retain(|pad| pad.device != device),
            Command::Output(device, output) => {
                if let Some(pad) = self.pads.iter_mut().find(|pad| pad.device == device) {
                    pad.wanted = output;
                }
            }
        }
    }

    /// Gives `device` the first gamepad interface with its ids that no other
    /// pad holds. gilrs names no interface, so two pads of one model are
    /// told apart only by the order they come in.
    fn connect(&mut self, device: InputDeviceId, family: PadFamily, vendor: u16, product: u16) {
        self.pads.retain(|pad| pad.device != device);
        let interfaces = self.backend.interfaces(vendor, product);
        let free = interfaces
            .into_iter()
            .find(|interface| interface.is_gamepad() && self.pads.iter().all(|pad| pad.path != interface.path));
        let Some(interface) = free else {
            tracing::warn!(
                device = device.0,
                "gamepad output not supported: the pad shows no HID gamepad interface; \
                 its trigger effects and light bar stay as they are"
            );
            return;
        };
        let link = match interface.transport {
            Some(transport) if transport == Transport::Usb || self.bluetooth => {
                let handle = self.backend.open(&interface);
                if handle.is_none() {
                    tracing::warn!(
                        device = device.0,
                        "gamepad output not supported: the pad's HID interface could not be opened \
                         (another program holds it, or access is not granted); \
                         its trigger effects and light bar stay as they are"
                    );
                }
                handle.map(|handle| (handle, transport))
            }
            _ => {
                tracing::warn!(
                    device = device.0,
                    "gamepad output not supported: the pad is not connected in a way this platform's \
                     reports reach; its trigger effects and light bar stay as they are"
                );
                None
            }
        };
        self.pads.push(WorkerPad {
            device,
            family,
            path: interface.path,
            link,
            sequence: 0,
            wanted: PadOutput::default(),
            sent: PadOutput::default(),
        });
    }

    /// Writes every pad whose wanted outputs differ from the sent ones. A pad
    /// that takes no report has gone away: its interface is closed, and the
    /// provider's disconnect removes it.
    pub(super) fn flush(&mut self) {
        for pad in &mut self.pads {
            if pad.wanted == pad.sent {
                continue;
            }
            let Some((handle, transport)) = &mut pad.link else {
                continue;
            };
            if let Some(report) = output_report(pad.family, *transport, &pad.wanted, pad.sequence) {
                if !handle.write(report.as_bytes()) {
                    tracing::debug!(
                        device = pad.device.0,
                        "gamepad went away while its outputs were written"
                    );
                    pad.link = None;
                    continue;
                }
                pad.sequence = (pad.sequence + 1) % 16;
            }
            pad.sent = pad.wanted;
        }
    }

    /// Turns off every trigger effect still set, so that no pad keeps
    /// pushing back once nothing drives it.
    pub(super) fn release(&mut self) {
        for pad in &mut self.pads {
            if pad.wanted.triggers.is_some() {
                pad.wanted.triggers = Some([InputTriggerEffect::Off; 2]);
            }
        }
        self.flush();
    }
}

/// Applies commands until their sender is dropped, writing once per burst so
/// that only a pad's newest outputs reach it, then releases the pads.
pub(super) fn run<B: HidBackend>(mut worker: Worker<B>, commands: &Receiver<Command>) {
    while let Ok(command) = commands.recv() {
        worker.apply(command);
        for command in commands.try_iter() {
            worker.apply(command);
        }
        worker.flush();
    }
    worker.release();
}

#[cfg(test)]
#[path = "../../tests/provider_gilrs/hid_haptics/worker.rs"]
mod tests;
