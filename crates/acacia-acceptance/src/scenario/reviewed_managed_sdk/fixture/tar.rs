// The managed SDK fixture builds its own ustar archive so the distribution it
// serves is byte-exact and needs no external tar. The writer is self-contained:
// nothing here knows about the SDK layout, only about tar records.

pub(super) struct TarEntry {
    path: String,
    contents: Vec<u8>,
    mode: u64,
}

impl TarEntry {
    pub(super) fn executable(path: impl Into<String>, contents: Vec<u8>) -> Self {
        Self {
            path: path.into(),
            contents,
            mode: 0o755,
        }
    }

    pub(super) fn file(path: impl Into<String>, contents: Vec<u8>) -> Self {
        Self {
            path: path.into(),
            contents,
            mode: 0o644,
        }
    }
}

pub(super) fn fixture_tar(entries: &[TarEntry]) -> Result<Vec<u8>, String> {
    let mut tar = Vec::new();
    for entry in entries {
        append_tar_entry(&mut tar, entry)?;
    }
    tar.resize(tar.len() + 1024, 0);
    Ok(tar)
}

fn append_tar_entry(tar: &mut Vec<u8>, entry: &TarEntry) -> Result<(), String> {
    let path = &entry.path;
    if path.len() > 100 {
        return Err("managed SDK fixture tar path exceeds 100 bytes".to_owned());
    }
    let mut header = [0_u8; 512];
    header[..path.len()].copy_from_slice(path.as_bytes());
    write_octal(&mut header[100..108], entry.mode)?;
    write_octal(&mut header[108..116], 0)?;
    write_octal(&mut header[116..124], 0)?;
    write_octal(&mut header[124..136], entry.contents.len() as u64)?;
    write_octal(&mut header[136..148], 0)?;
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let checksum: u64 = header.iter().map(|byte| u64::from(*byte)).sum();
    let encoded = format!("{checksum:06o}\0 ");
    header[148..156].copy_from_slice(encoded.as_bytes());
    tar.extend_from_slice(&header);
    tar.extend_from_slice(&entry.contents);
    let padded = entry.contents.len().div_ceil(512) * 512;
    tar.resize(tar.len() + padded - entry.contents.len(), 0);
    Ok(())
}

fn write_octal(field: &mut [u8], value: u64) -> Result<(), String> {
    let width = field.len().saturating_sub(1);
    let encoded = format!("{value:0width$o}\0");
    if encoded.len() != field.len() {
        return Err(format!(
            "tar value {value} does not fit {} bytes",
            field.len()
        ));
    }
    field.copy_from_slice(encoded.as_bytes());
    Ok(())
}
