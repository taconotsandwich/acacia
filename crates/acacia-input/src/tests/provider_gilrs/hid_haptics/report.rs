use super::*;
use crate::types::InputTriggerEffect::{Off, Resistance, Vibration, Weapon};

fn bytes(hex: &str) -> Vec<u8> {
    hex.split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect()
}

fn padded(hex: &str, len: usize) -> Vec<u8> {
    let mut report = bytes(hex);
    assert!(report.len() <= len);
    report.resize(len, 0);
    report
}

/// The ids are `USB_VENDOR_ID_SONY`, `USB_DEVICE_ID_SONY_PS5_CONTROLLER`,
/// `..._PS5_CONTROLLER_2`, `..._PS4_CONTROLLER`, `..._PS4_CONTROLLER_2` and
/// `..._PS4_CONTROLLER_DONGLE` of the Linux kernel's `drivers/hid/hid-ids.h`
/// (v6.12).
#[test]
fn a_pad_family_comes_from_the_sony_ids_alone() {
    for product in [0x0CE6, 0x0DF2] {
        assert_eq!(PadFamily::from_ids(0x054C, product), Some(PadFamily::DualSense));
    }
    for product in [0x05C4, 0x09CC, 0x0BA0] {
        assert_eq!(PadFamily::from_ids(0x054C, product), Some(PadFamily::DualShock4));
    }
    for (vendor, product) in [(0x054C, 0x0268), (0x045E, 0x0CE6), (0x045E, 0x0B13), (0, 0)] {
        assert_eq!(PadFamily::from_ids(vendor, product), None);
    }
}

#[test]
fn a_family_has_the_outputs_its_pad_carries() {
    use PadOutputKind::{LightBar, TriggerEffects, TriggerMotors};
    assert!(PadFamily::DualSense.has(TriggerEffects));
    assert!(PadFamily::DualSense.has(LightBar));
    assert!(!PadFamily::DualSense.has(TriggerMotors));
    assert!(!PadFamily::DualShock4.has(TriggerEffects));
    assert!(PadFamily::DualShock4.has(LightBar));
    assert!(!PadFamily::DualShock4.has(TriggerMotors));
}

/// The modes and their parameter bytes are those of `Off`, `Feedback`,
/// `Weapon` and `Vibration` in Nielk1's "DualSense Trigger Effect
/// Documentation" (`ExtendInput.DataTools.DualSense.TriggerEffectGenerator.cs`,
/// gist 6d54cc2c00d2201ccb8c2720ad7538db), whose `Apple` wrappers scale a 0
/// to 1 position by 9 and a strength by 8 and round; `DS_TRIGGER_EFFECT_*` in
/// dualsensectl's `main.c` (v0.5) names the same modes.
#[test]
fn a_trigger_effect_becomes_its_mode_and_parameter_bytes() {
    for (effect, expected) in [
        (Off, "05"),
        (
            Resistance {
                start: 0.0,
                strength: 1.0,
            },
            "21 FF 03 FF FF FF 3F",
        ),
        (
            Resistance {
                start: 0.5,
                strength: 0.5,
            },
            "21 E0 03 00 80 6D 1B",
        ),
        (
            Resistance {
                start: 0.5,
                strength: 0.05,
            },
            "05",
        ),
        (
            Weapon {
                start: 0.25,
                end: 0.75,
                strength: 1.0,
            },
            "25 84 00 07",
        ),
        (
            Weapon {
                start: 0.0,
                end: 1.0,
                strength: 1.0,
            },
            "25 04 01 07",
        ),
        (
            Weapon {
                start: 0.9,
                end: 1.0,
                strength: 0.5,
            },
            "25 80 01 03",
        ),
        (
            Weapon {
                start: 0.25,
                end: 0.75,
                strength: 0.0,
            },
            "05",
        ),
        (
            Vibration {
                start: 1.0,
                amplitude: 0.25,
                frequency: 40.0,
            },
            "26 00 02 00 00 00 08 00 00 28",
        ),
        (
            Vibration {
                start: 0.0,
                amplitude: 1.0,
                frequency: 300.0,
            },
            "26 FF 03 FF FF FF 3F 00 00 FF",
        ),
        (
            Vibration {
                start: 1.0,
                amplitude: 0.25,
                frequency: 0.2,
            },
            "26 00 02 00 00 00 08 00 00 01",
        ),
        (
            Vibration {
                start: 0.0,
                amplitude: 0.0,
                frequency: 40.0,
            },
            "05",
        ),
        (
            Vibration {
                start: 0.0,
                amplitude: 1.0,
                frequency: 0.0,
            },
            "05",
        ),
        (
            Vibration {
                start: 0.0,
                amplitude: 1.0,
                frequency: f32::NAN,
            },
            "05",
        ),
        (
            Resistance {
                start: f32::NAN,
                strength: 2.0,
            },
            "21 FF 03 FF FF FF 3F",
        ),
    ] {
        assert_eq!(trigger_block(effect).to_vec(), padded(expected, 11), "{effect:?}");
    }
}

/// The report is `struct dualsense_output_report_usb` of the Linux kernel's
/// `drivers/hid/hid-playstation.c` (v6.12): id `0x02`, the 47 common bytes,
/// 63 bytes in all, with the light bar flag `BIT(2)` of `valid_flag1` and
/// its colour in the last three common bytes. The trigger blocks lie where
/// `DS5EffectsState_t` of SDL's `src/joystick/hidapi/SDL_hidapi_ps5.c`
/// (release-2.30.0) puts `rgucRightTriggerEffect` (10) and
/// `rgucLeftTriggerEffect` (21), under the flags
/// `DS_OUTPUT_VALID_FLAG0_RIGHT_TRIGGER_MOTOR_ENABLE` `BIT(2)` and
/// `..._LEFT_TRIGGER_MOTOR_ENABLE` `BIT(3)` of dualsensectl's `main.c` (v0.5).
#[test]
fn a_dualsense_usb_report_carries_both_triggers_and_the_light_bar() {
    let output = PadOutput {
        triggers: Some([
            Resistance {
                start: 0.5,
                strength: 0.5,
            },
            Weapon {
                start: 0.25,
                end: 0.75,
                strength: 1.0,
            },
        ]),
        light_bar: Some([0x00, 0x80, 0xFF]),
    };
    let report = output_report(PadFamily::DualSense, Transport::Usb, &output, 9).unwrap();
    let mut expected = padded("02 0C 04", 63);
    expected[11..15].copy_from_slice(&bytes("25 84 00 07"));
    expected[22..29].copy_from_slice(&bytes("21 E0 03 00 80 6D 1B"));
    expected[45..48].copy_from_slice(&bytes("00 80 FF"));
    assert_eq!(report.as_bytes(), expected);
}

#[test]
fn a_dualsense_report_touches_only_the_outputs_asked_for() {
    let triggers = PadOutput {
        triggers: Some([Off, Off]),
        light_bar: None,
    };
    let report = output_report(PadFamily::DualSense, Transport::Usb, &triggers, 0).unwrap();
    let mut expected = padded("02 0C 00", 63);
    expected[11] = 0x05;
    expected[22] = 0x05;
    assert_eq!(report.as_bytes(), expected);

    let light = PadOutput {
        triggers: None,
        light_bar: Some([1, 2, 3]),
    };
    let report = output_report(PadFamily::DualSense, Transport::Usb, &light, 0).unwrap();
    let mut expected = padded("02 00 04", 63);
    expected[45..48].copy_from_slice(&[1, 2, 3]);
    assert_eq!(report.as_bytes(), expected);

    for transport in [Transport::Usb, Transport::Bluetooth] {
        assert_eq!(
            output_report(PadFamily::DualSense, transport, &PadOutput::default(), 0),
            None
        );
    }
}

/// The report is `struct dualsense_output_report_bt` of the Linux kernel's
/// `drivers/hid/hid-playstation.c` (v6.12): id `0x31`, the sequence number in
/// the high four bits of the next byte, the tag `DS_OUTPUT_TAG` `0x10`, the
/// common bytes from byte 3, and in the last four of its 78 bytes the
/// CRC-32 that `dualsense_send_output_report` computes over the seed
/// `PS_OUTPUT_CRC32_SEED` `0xA2` and the 74 bytes before it, little-endian.
#[test]
fn a_dualsense_bluetooth_report_is_numbered_tagged_and_signed() {
    let light = PadOutput {
        triggers: None,
        light_bar: Some([0xFF, 0x00, 0x00]),
    };
    let report = output_report(PadFamily::DualSense, Transport::Bluetooth, &light, 15).unwrap();
    let mut expected = padded("31 F0 10 00 04", 78);
    expected[47] = 0xFF;
    expected[74..].copy_from_slice(&bytes("01 10 61 AB"));
    assert_eq!(report.as_bytes(), expected);

    let output = PadOutput {
        triggers: Some([
            Resistance {
                start: 0.5,
                strength: 0.5,
            },
            Weapon {
                start: 0.25,
                end: 0.75,
                strength: 1.0,
            },
        ]),
        light_bar: Some([0x00, 0x80, 0xFF]),
    };
    let report = output_report(PadFamily::DualSense, Transport::Bluetooth, &output, 3).unwrap();
    let report = report.as_bytes();
    assert_eq!(report.len(), 78);
    assert_eq!(report[..5], bytes("31 30 10 0C 04"));
    assert_eq!(report[13..17], bytes("25 84 00 07"));
    assert_eq!(report[24..31], bytes("21 E0 03 00 80 6D 1B"));
    assert_eq!(report[47..50], bytes("00 80 FF"));
    assert_eq!(report[74..], bytes("D2 04 AB AA"));

    let wrapped = output_report(PadFamily::DualSense, Transport::Bluetooth, &light, 16 + 15).unwrap();
    assert_eq!(wrapped.as_bytes(), expected, "only the low four bits number a report");
}

/// The reports are `struct dualshock4_output_report_usb` and `..._bt` of the
/// Linux kernel's `drivers/hid/hid-playstation.c` (v6.12). USB: id `0x05`,
/// then the common bytes with `DS4_OUTPUT_VALID_FLAG0_LED` `0x02` and the
/// colour in bytes 5 to 7 of them, 32 bytes in all. Bluetooth: id `0x11`,
/// `DS4_OUTPUT_HWCTL_HID | DS4_OUTPUT_HWCTL_CRC32` (`0xC0`), a zero audio
/// byte, the common bytes, and in the last four of its 78 bytes the CRC-32
/// over the seed `0xA2` and the 74 bytes before it, as
/// `dualshock4_output_worker` computes it.
#[test]
fn a_dualshock4_report_carries_the_light_bar_alone() {
    let output = PadOutput {
        triggers: Some([
            Resistance {
                start: 0.0,
                strength: 1.0,
            },
            Off,
        ]),
        light_bar: Some([0x10, 0x20, 0x30]),
    };
    let usb = output_report(PadFamily::DualShock4, Transport::Usb, &output, 5).unwrap();
    assert_eq!(usb.as_bytes(), padded("05 02 00 00 00 00 10 20 30", 32));

    let bluetooth = output_report(PadFamily::DualShock4, Transport::Bluetooth, &output, 5).unwrap();
    let mut expected = padded("11 C0 00 02 00 00 00 00 10 20 30", 78);
    expected[74..].copy_from_slice(&bytes("BE 48 5B AE"));
    assert_eq!(bluetooth.as_bytes(), expected);

    let no_light = PadOutput {
        triggers: output.triggers,
        light_bar: None,
    };
    for transport in [Transport::Usb, Transport::Bluetooth] {
        assert_eq!(output_report(PadFamily::DualShock4, transport, &no_light, 0), None);
    }
}

/// `0xCBF43926` is the check value of CRC-32/ISO-HDLC, the CRC the kernel's
/// `crc32_le` computes, for the ASCII digits 1 to 9.
#[test]
fn the_checksum_is_the_common_crc32() {
    assert_eq!(crc32(b'1', b"23456789"), 0xCBF4_3926);
}
