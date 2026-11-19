pub fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = kind.to_vec();
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if !data.len().is_multiple_of(2) {
        out.push(0);
    }
    out
}

pub fn list(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut payload = kind.to_vec();
    payload.extend_from_slice(data);
    chunk(b"LIST", &payload)
}

pub fn sample_options(root: u16, fine: i16, db: i32, looping: Option<(u32, u32)>) -> Vec<u8> {
    let mut data = 24u32.to_le_bytes().to_vec();
    data.extend_from_slice(&root.to_le_bytes());
    data.extend_from_slice(&fine.to_le_bytes());
    data.extend_from_slice(&(db * 655_360).to_le_bytes());
    data.extend_from_slice(&3u32.to_le_bytes());
    data.extend_from_slice(&u32::from(looping.is_some()).to_le_bytes());
    data.extend_from_slice(&[0xa5; 4]);
    if let Some((start, length)) = looping {
        for value in [20u32, 0, start, length, 0xa5a5a5a5] {
            data.extend_from_slice(&value.to_le_bytes());
        }
    }
    chunk(b"wsmp", &data)
}

pub fn wave(bits: u16, pcm: &[u8], options: &[u8]) -> Vec<u8> {
    let mut format = Vec::new();
    for value in [1u16, 1] {
        format.extend_from_slice(&value.to_le_bytes());
    }
    format.extend_from_slice(&48_000u32.to_le_bytes());
    format.extend_from_slice(&(48_000u32 * u32::from(bits / 8)).to_le_bytes());
    format.extend_from_slice(&(bits / 8).to_le_bytes());
    format.extend_from_slice(&bits.to_le_bytes());
    list(
        b"wave",
        &[
            options,
            &chunk(b"data", pcm),
            &chunk(b"JUNK", &[1, 2, 3]),
            &chunk(b"fmt ", &format),
        ]
        .concat(),
    )
}

pub fn articulation(connections: &[(u16, u16, u16, u16, i32)]) -> Vec<u8> {
    let mut data = 12u32.to_le_bytes().to_vec();
    data.extend_from_slice(&(connections.len() as u32).to_le_bytes());
    data.extend_from_slice(&[0xa5; 4]);
    for &(source, control, destination, transform, scale) in connections {
        for value in [source, control, destination, transform] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        data.extend_from_slice(&scale.to_le_bytes());
    }
    list(b"lart", &chunk(b"art1", &data))
}

pub fn region(cue: u32, options: &[u8], art: &[u8]) -> Vec<u8> {
    let mut header = Vec::new();
    for value in [0u16, 127, 64, 127, 1, 5] {
        header.extend_from_slice(&value.to_le_bytes());
    }
    let mut link = vec![0; 4];
    link.extend_from_slice(&1u32.to_le_bytes());
    link.extend_from_slice(&cue.to_le_bytes());
    list(
        b"rgn ",
        &[
            options,
            art,
            &chunk(b"wlnk", &link),
            &chunk(b"rgnh", &header),
        ]
        .concat(),
    )
}

pub fn collection(regions: &[Vec<u8>], art: &[u8], cues: &[u32], pool: &[u8]) -> Vec<u8> {
    let mut header = (regions.len() as u32).to_le_bytes().to_vec();
    header.extend_from_slice(&0x8000_0102u32.to_le_bytes());
    header.extend_from_slice(&7u32.to_le_bytes());
    let instrument = list(
        b"ins ",
        &[
            list(b"INFO", &chunk(b"INAM", b"test instrument\0")),
            list(b"lrgn", &regions.concat()),
            art.to_vec(),
            chunk(b"insh", &header),
        ]
        .concat(),
    );
    let mut table = 12u32.to_le_bytes().to_vec();
    table.extend_from_slice(&(cues.len() as u32).to_le_bytes());
    table.extend_from_slice(&[0xa5; 4]);
    for cue in cues {
        table.extend_from_slice(&cue.to_le_bytes());
    }
    let data = [
        b"DLS ".to_vec(),
        list(b"wvpl", pool),
        chunk(b"JUNK", &[1, 2, 3]),
        list(b"lins", &instrument),
        chunk(b"ptbl", &table),
        chunk(b"colh", &1u32.to_le_bytes()),
    ]
    .concat();
    chunk(b"RIFF", &data)
}

pub fn simple() -> Vec<u8> {
    let pcm = wave(8, &[0, 128, 255, 64], &[]);
    collection(&[region(0, &[], &[])], &[], &[0], &pcm)
}
