//! The HID output reports that set a PlayStation pad's adaptive triggers and
//! light bar. Every function here is pure: bytes out of values.

use super::super::outputs::PadOutputKind;
use crate::types::InputTriggerEffect;

const SONY: u16 = 0x054C;

/// A pad family whose output reports this module builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum PadFamily {
    DualSense,
    DualShock4,
}

impl PadFamily {
    /// The family of the pad with these USB ids, when this module writes to
    /// it.
    pub(in super::super) fn from_ids(vendor: u16, product: u16) -> Option<Self> {
        match (vendor, product) {
            (SONY, 0x0CE6 | 0x0DF2) => Some(Self::DualSense),
            (SONY, 0x05C4 | 0x09CC | 0x0BA0) => Some(Self::DualShock4),
            _ => None,
        }
    }

    /// Whether a pad of the family has `output`.
    pub(in super::super) fn has(self, output: PadOutputKind) -> bool {
        match output {
            PadOutputKind::TriggerMotors => false,
            PadOutputKind::TriggerEffects => self == Self::DualSense,
            PadOutputKind::LightBar => true,
        }
    }
}

/// How a pad's HID interface reaches the computer; it decides the report's
/// header, length and checksum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum Transport {
    Usb,
    Bluetooth,
}

/// What a pad's outputs are set to. An output left `None` was never asked
/// for, and no report touches it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(in super::super) struct PadOutput {
    /// The left and the right trigger's effect, indexed as `GamepadTrigger`.
    pub(in super::super) triggers: Option<[InputTriggerEffect; 2]>,
    /// The light bar's red, green and blue.
    pub(in super::super) light_bar: Option<[u8; 3]>,
}

const LONGEST_REPORT: usize = 78;

/// One output report, report id first, as the pad's HID interface takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in super::super) struct OutputReport {
    bytes: [u8; LONGEST_REPORT],
    len: usize,
}

impl OutputReport {
    fn new(len: usize, id: u8) -> Self {
        let mut bytes = [0; LONGEST_REPORT];
        bytes[0] = id;
        Self { bytes, len }
    }

    pub(in super::super) fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    /// Writes the checksum a Bluetooth report ends in: the CRC-32 of the
    /// output header byte `0xA2` and every byte before the checksum, least
    /// significant byte first.
    fn sign(mut self) -> Self {
        let end = self.len - 4;
        let checksum = crc32(0xA2, &self.bytes[..end]);
        self.bytes[end..self.len].copy_from_slice(&checksum.to_le_bytes());
        self
    }
}

/// The report that sets a pad of `family` to `output`, or `None` when
/// `output` asks for nothing the family has. `sequence` numbers a DualSense's
/// Bluetooth reports, 0 to 15.
pub(in super::super) fn output_report(
    family: PadFamily,
    transport: Transport,
    output: &PadOutput,
    sequence: u8,
) -> Option<OutputReport> {
    match family {
        PadFamily::DualSense => dualsense_report(transport, output, sequence),
        PadFamily::DualShock4 => dualshock4_report(transport, output),
    }
}

const DUALSENSE_RIGHT_TRIGGER: u8 = 0x04;
const DUALSENSE_LEFT_TRIGGER: u8 = 0x08;
const DUALSENSE_LIGHT_BAR: u8 = 0x04;

fn dualsense_report(transport: Transport, output: &PadOutput, sequence: u8) -> Option<OutputReport> {
    if output.triggers.is_none() && output.light_bar.is_none() {
        return None;
    }
    let mut common = [0; 47];
    if let Some([left, right]) = output.triggers {
        common[0] = DUALSENSE_RIGHT_TRIGGER | DUALSENSE_LEFT_TRIGGER;
        common[10..21].copy_from_slice(&trigger_block(right));
        common[21..32].copy_from_slice(&trigger_block(left));
    }
    if let Some(color) = output.light_bar {
        common[1] = DUALSENSE_LIGHT_BAR;
        common[44..47].copy_from_slice(&color);
    }
    Some(match transport {
        Transport::Usb => {
            let mut report = OutputReport::new(63, 0x02);
            report.bytes[1..48].copy_from_slice(&common);
            report
        }
        Transport::Bluetooth => {
            let mut report = OutputReport::new(78, 0x31);
            report.bytes[1] = (sequence & 0x0F) << 4;
            report.bytes[2] = 0x10;
            report.bytes[3..50].copy_from_slice(&common);
            report.sign()
        }
    })
}

const DUALSHOCK4_LIGHT_BAR: u8 = 0x02;
const DUALSHOCK4_BLUETOOTH_HID_WITH_CHECKSUM: u8 = 0x80 | 0x40;

fn dualshock4_report(transport: Transport, output: &PadOutput) -> Option<OutputReport> {
    let color = output.light_bar?;
    let mut common = [0; 10];
    common[0] = DUALSHOCK4_LIGHT_BAR;
    common[5..8].copy_from_slice(&color);
    Some(match transport {
        Transport::Usb => {
            let mut report = OutputReport::new(32, 0x05);
            report.bytes[1..11].copy_from_slice(&common);
            report
        }
        Transport::Bluetooth => {
            let mut report = OutputReport::new(78, 0x11);
            report.bytes[1] = DUALSHOCK4_BLUETOOTH_HID_WITH_CHECKSUM;
            report.bytes[3..13].copy_from_slice(&common);
            report.sign()
        }
    })
}

const TRIGGER_OFF: u8 = 0x05;
const TRIGGER_RESISTANCE: u8 = 0x21;
const TRIGGER_WEAPON: u8 = 0x25;
const TRIGGER_VIBRATION: u8 = 0x26;

/// The eleven bytes that set one DualSense trigger: the mode, then its
/// parameters. The trigger's pull is ten zones, 0 at rest to 9 fully pulled,
/// and a strength is one of eight levels; an effect whose strength rounds to
/// no level is off.
fn trigger_block(effect: InputTriggerEffect) -> [u8; 11] {
    let mut block = [0; 11];
    block[0] = TRIGGER_OFF;
    match effect {
        InputTriggerEffect::Off => {}
        InputTriggerEffect::Resistance { start, strength } => {
            let level = level(strength);
            if level > 0 {
                zoned(&mut block, TRIGGER_RESISTANCE, zone(start), level);
            }
        }
        InputTriggerEffect::Weapon { start, end, strength } => {
            let level = level(strength);
            if level > 0 {
                // The pad takes a start in zones 2 to 7 and an end after it,
                // up to zone 8.
                let start = zone(start).clamp(2, 7);
                let end = zone(end).clamp(start + 1, 8);
                let zones = (1u16 << start) | (1u16 << end);
                block[0] = TRIGGER_WEAPON;
                block[1..3].copy_from_slice(&zones.to_le_bytes());
                block[3] = level - 1;
            }
        }
        InputTriggerEffect::Vibration {
            start,
            amplitude,
            frequency,
        } => {
            let level = level(amplitude);
            let hertz = if frequency > 0.0 {
                frequency.round().clamp(1.0, 255.0) as u8
            } else {
                0
            };
            if level > 0 && hertz > 0 {
                zoned(&mut block, TRIGGER_VIBRATION, zone(start), level);
                block[9] = hertz;
            }
        }
    }
    block
}

/// The zone of the pull at `position`, 0 to 1.
fn zone(position: f32) -> u8 {
    (position.clamp(0.0, 1.0) * 9.0).round() as u8
}

/// The level of `strength`, 0 to 1: 0 for none, then 1 to 8.
fn level(strength: f32) -> u8 {
    (strength.clamp(0.0, 1.0) * 8.0).round() as u8
}

/// Fills a block whose effect acts with `level` in every zone from `start`
/// on: a bit per active zone, then three bits of `level - 1` per zone.
fn zoned(block: &mut [u8; 11], mode: u8, start: u8, level: u8) {
    let mut active = 0u16;
    let mut levels = 0u32;
    for zone in start..10 {
        active |= 1 << zone;
        levels |= u32::from(level - 1) << (3 * zone);
    }
    block[0] = mode;
    block[1..3].copy_from_slice(&active.to_le_bytes());
    block[3..7].copy_from_slice(&levels.to_le_bytes());
}

/// The CRC-32 (reflected polynomial `0xEDB88320`) of `first` followed by
/// `rest`.
fn crc32(first: u8, rest: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in std::iter::once(first).chain(rest.iter().copied()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

#[cfg(test)]
#[path = "../../tests/provider_gilrs/hid_haptics/report.rs"]
mod tests;
