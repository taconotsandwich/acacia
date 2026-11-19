use std::{fs, path::Path};

pub(super) fn add_to_project(project: &Path) {
    let mut wave = Vec::with_capacity(1004);
    wave.extend_from_slice(b"RIFF");
    wave.extend_from_slice(&996_u32.to_le_bytes());
    wave.extend_from_slice(b"WAVEfmt ");
    wave.extend_from_slice(&16_u32.to_le_bytes());
    wave.extend_from_slice(&1_u16.to_le_bytes());
    wave.extend_from_slice(&1_u16.to_le_bytes());
    wave.extend_from_slice(&48_000_u32.to_le_bytes());
    wave.extend_from_slice(&96_000_u32.to_le_bytes());
    wave.extend_from_slice(&2_u16.to_le_bytes());
    wave.extend_from_slice(&16_u16.to_le_bytes());
    wave.extend_from_slice(b"data");
    wave.extend_from_slice(&960_u32.to_le_bytes());
    for _ in 0..480 {
        wave.extend_from_slice(&8192_i16.to_le_bytes());
    }
    fs::write(project.join("assets/audio/bank_tone.wav"), wave).unwrap();
    fs::write(
        project.join("assets/audio/bank_event.acaciadata"),
        include_str!("bank_event.acaciadata"),
    )
    .unwrap();
}
