pub(super) fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut bytes = id.to_vec();
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    if !data.len().is_multiple_of(2) {
        bytes.push(0);
    }
    bytes
}

pub(super) fn words(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

pub(super) fn wav(extra: &[u8]) -> Vec<u8> {
    wav_data(extra, &[0; 400])
}

pub(super) fn wav_data(extra: &[u8], data: &[u8]) -> Vec<u8> {
    let mut payload = b"WAVE".to_vec();
    payload.extend(chunk(b"JUNK", &[1, 2, 3]));
    let mut format = Vec::new();
    format.extend(1u16.to_le_bytes());
    format.extend(2u16.to_le_bytes());
    format.extend(1000u32.to_le_bytes());
    format.extend(4000u32.to_le_bytes());
    format.extend(4u16.to_le_bytes());
    format.extend(16u16.to_le_bytes());
    payload.extend(chunk(b"fmt ", &format));
    payload.extend(chunk(b"data", data));
    payload.extend(extra);
    chunk(b"RIFF", &payload)
}

pub(super) fn metadata() -> Vec<u8> {
    let mut list = b"adtl".to_vec();
    let mut label = words(&[7]);
    label.extend(b"Chorus\0");
    list.extend(chunk(b"labl", &label));
    let mut note = words(&[7]);
    note.extend(b"Sing\0");
    list.extend(chunk(b"note", &note));
    let mut result = chunk(b"LIST", &list);
    let data = u32::from_le_bytes(*b"data");
    result.extend(chunk(
        b"cue ",
        &words(&[2, 7, 999, data, 0, 0, 40, 3, 0, data, 0, 0, 10]),
    ));
    result.extend(chunk(
        b"smpl",
        &words(&[
            0, 0, 0, 60, 0, 0, 0, 2, 0, 7, 0, 40, 79, 0, 0, 8, 1, 20, 29, 0x80000000, 3,
        ]),
    ));
    result
}

pub(super) fn extensible_wav(mask: u32, channels: u16) -> Vec<u8> {
    let mut format = Vec::new();
    format.extend(0xfffeu16.to_le_bytes());
    format.extend(channels.to_le_bytes());
    format.extend(48_000u32.to_le_bytes());
    format.extend((48_000u32 * u32::from(channels) * 4).to_le_bytes());
    format.extend((channels * 4).to_le_bytes());
    format.extend(32u16.to_le_bytes());
    format.extend(22u16.to_le_bytes());
    format.extend(32u16.to_le_bytes());
    format.extend(mask.to_le_bytes());
    format.extend(3u16.to_le_bytes());
    format.extend([0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
    let mut payload = b"WAVE".to_vec();
    payload.extend(chunk(b"fmt ", &format));
    let data: Vec<_> = (0..16 * usize::from(channels))
        .flat_map(|index| (index as f32 / 128.0).to_le_bytes())
        .collect();
    payload.extend(chunk(b"data", &data));
    chunk(b"RIFF", &payload)
}
