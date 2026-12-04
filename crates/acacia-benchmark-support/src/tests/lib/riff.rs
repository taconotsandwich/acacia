//! Reads back the RIFF bytes the audio fixtures build.

pub(crate) type Chunk<'a> = ([u8; 4], &'a [u8]);

/// Splits bytes into RIFF chunks: a four-byte id, a little-endian length,
/// the data, and a zero pad byte after odd-sized data. Fails unless the
/// chunks cover the bytes exactly.
pub(crate) fn chunks(mut bytes: &[u8]) -> Vec<Chunk<'_>> {
    let mut chunks = Vec::new();
    while !bytes.is_empty() {
        assert!(bytes.len() >= 8, "truncated chunk header");
        let id: [u8; 4] = bytes[..4].try_into().unwrap();
        let len = u32_at(bytes, 4) as usize;
        let padded = len + len % 2;
        assert!(bytes.len() >= 8 + padded, "chunk {id:?} runs past the end");
        chunks.push((id, &bytes[8..8 + len]));
        if len % 2 == 1 {
            assert_eq!(bytes[8 + len], 0, "chunk {id:?} pad byte");
        }
        bytes = &bytes[8 + padded..];
    }
    chunks
}

/// Splits a `RIFF` or `LIST` chunk's data into its form type and chunks.
pub(crate) fn form(data: &[u8]) -> ([u8; 4], Vec<Chunk<'_>>) {
    let (kind, rest) = data.split_at(4);
    (kind.try_into().unwrap(), chunks(rest))
}

pub(crate) fn ids(chunks: &[Chunk<'_>]) -> Vec<[u8; 4]> {
    chunks.iter().map(|(id, _)| *id).collect()
}

pub(crate) fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

pub(crate) fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

pub(crate) fn u32s(bytes: &[u8]) -> Vec<u32> {
    let (words, rest) = bytes.as_chunks::<4>();
    assert!(rest.is_empty(), "not whole little-endian words");
    words.iter().map(|word| u32::from_le_bytes(*word)).collect()
}
