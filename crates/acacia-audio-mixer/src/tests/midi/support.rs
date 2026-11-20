use super::*;
pub(super) fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], bytes: &[u8]) {
    out.extend_from_slice(kind);
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

pub(super) fn smf(format: u16, division: u16, tracks: &[&[u8]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut header = Vec::new();
    header.extend_from_slice(&format.to_be_bytes());
    header.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
    header.extend_from_slice(&division.to_be_bytes());
    chunk(&mut bytes, b"MThd", &header);
    for track in tracks {
        chunk(&mut bytes, b"MTrk", track);
    }
    bytes
}

pub(super) fn parse(bytes: &[u8]) -> MidiFile {
    MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        bytes,
        MidiFileOptions::default(),
    )
    .unwrap()
}
