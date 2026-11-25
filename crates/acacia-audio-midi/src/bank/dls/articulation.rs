use super::*;
use std::collections::BTreeSet;

pub(super) fn read(bytes: &[u8]) -> Result<MidiArticulation, AudioError> {
    let mut result = MidiArticulation::default();
    let mut seen = BTreeSet::new();
    let mut count = 0;
    for chunk in Chunks::new(bytes) {
        let chunk = chunk?;
        if chunk.kind != b"art1" {
            continue;
        }
        let connections = riff::records(chunk.data, 8, 12, 4, 256)?;
        count += connections.len() / 12;
        if count > 256 {
            return Err(invalid("DLS articulation connection budget exceeded"));
        }
        for connection in connections.as_chunks::<12>().0 {
            let source = u16_at(connection, 0)?;
            let control = u16_at(connection, 2)?;
            let destination = u16_at(connection, 4)?;
            let transform = u16_at(connection, 6)?;
            let scale = u32_at(connection, 8)? as i32;
            if !seen.insert((source, control, destination, transform)) {
                return Err(invalid("duplicate DLS articulation connection"));
            }
            // DLS1 uses linear transforms for its explicit connections. Other
            // tuples are extension data; the architecture supplies the fixed
            // MIDI volume/expression/velocity/pitch-wheel connections itself.
            if transform == 0 {
                apply(&mut result, source, control, destination, scale)?;
            }
        }
    }
    result.validate()?;
    Ok(result)
}
test_access! {

fn apply(
    art: &mut MidiArticulation,
    source: u16,
    control: u16,
    destination: u16,
    scale: i32,
) -> Result<(), AudioError> {
    let units = scale as f32 / 65_536.0;
    match (source, control, destination) {
        (0, 0, 0x0104) => art.lfo_hz = 440.0 * 2.0_f32.powf((units - 6900.0) / 1200.0),
        (0, 0, 0x0105) => art.lfo_delay_seconds = seconds(scale),
        (1, 0, 1) => art.lfo_gain_db = units / 10.0,
        (1, 0, 3) => art.lfo_pitch_cents = units,
        (1, 0x81, 1) => art.mod_wheel_gain_db = units / 10.0,
        (1, 0x81, 3) => art.mod_wheel_pitch_cents = units,
        (0, 0, 0x0206) => art.amplitude.attack_seconds = seconds(scale),
        (0, 0, 0x0207) => art.amplitude.decay_seconds = seconds(scale),
        (0, 0, 0x0209) => art.amplitude.release_seconds = seconds(scale),
        (0, 0, 0x020a) => art.amplitude.sustain = units / 1000.0,
        (2, 0, 0x0206) => art.amplitude.velocity_attack_cents = units,
        (3, 0, 0x0207) => art.amplitude.key_decay_cents = units,
        (0, 0, 0x030a) => art.pitch.attack_seconds = seconds(scale),
        (0, 0, 0x030b) => art.pitch.decay_seconds = seconds(scale),
        (0, 0, 0x030d) => art.pitch.release_seconds = seconds(scale),
        (0, 0, 0x030e) => art.pitch.sustain = units / 1000.0,
        (2, 0, 0x030a) => art.pitch.velocity_attack_cents = units,
        (3, 0, 0x030b) => art.pitch.key_decay_cents = units,
        (5, 0, 3) => art.pitch_envelope_cents = units,
        (0, 0, 4) => art.pan = units / 500.0,
        (3, 0, 3) => {
            if ![0, 12_800 * 65_536].contains(&scale) {
                return Err(unsupported(
                    "DLS Level 1 key tracking must be zero or 12800 cents",
                ));
            }
            art.key_tracking = scale != 0;
        }
        _ => {}
    }
    Ok(())
}
}

fn seconds(scale: i32) -> f32 {
    if scale == i32::MIN {
        0.0
    } else {
        2.0_f32.powf(scale as f32 / (65_536.0 * 1200.0))
    }
}
