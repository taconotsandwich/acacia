//! `field_map.bin` container: the versioned header (`ACSF` magic + version)
//! and the per-type blob table that the post-build FieldScanner emits. Parsing
//! yields the [`FieldBlobEntry`] list registered at engine startup.

use std::io::{self, Read};
use std::path::Path;

use super::types::{DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry, VERSION};

pub(crate) const MAGIC: &[u8; 4] = b"ACSF";

/// Load `field_map.bin` from the given path.
/// Returns an empty vec if the file does not exist.
pub fn load_field_map(path: &Path) -> io::Result<Vec<FieldBlobEntry>> {
    if !path.exists() {
        return Ok(Vec::new());
    }

    let data = std::fs::read(path)?;
    parse_field_map(&data)
}

/// Parse a `field_map.bin` from a byte slice.
pub fn parse_field_map(data: &[u8]) -> io::Result<Vec<FieldBlobEntry>> {
    let mut cursor = io::Cursor::new(data);

    let mut magic = [0u8; 4];
    cursor.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad field_map magic",
        ));
    }

    let version = read_u16_le(&mut cursor)?;
    if version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported field_map version: {version}"),
        ));
    }

    let entry_count = read_u16_le(&mut cursor)? as usize;
    let mut entries = Vec::with_capacity(entry_count);

    for _ in 0..entry_count {
        let type_id = read_u64_le(&mut cursor)?;
        let blob_size = read_u32_le(&mut cursor)?;
        let blob_alignment = read_u32_le(&mut cursor)?;
        let field_count = read_u16_le(&mut cursor)? as usize;

        let mut fields = Vec::with_capacity(field_count);
        for _ in 0..field_count {
            let mut tag = [0u8; 1];
            cursor.read_exact(&mut tag)?;
            let type_tag = tag[0];

            let ecs_offset = read_u16_le(&mut cursor)?;

            let name_len = read_u16_le(&mut cursor)? as usize;
            let mut name_bytes = vec![0u8; name_len];
            cursor.read_exact(&mut name_bytes)?;
            let name = String::from_utf8(name_bytes)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

            fields.push(FieldEntry {
                type_tag,
                ecs_offset,
                name,
            });
        }

        let dynamic_count = read_u16_le(&mut cursor)? as usize;

        let mut dynamic_fields = Vec::with_capacity(dynamic_count);
        for _ in 0..dynamic_count {
            let mut kind = [0u8; 1];
            cursor.read_exact(&mut kind)?;
            let kind = DynamicFieldKind::from_u8(kind[0])?;

            let mut tags = [0u8; 3];
            cursor.read_exact(&mut tags)?;

            let name_len = read_u16_le(&mut cursor)? as usize;
            let mut name_bytes = vec![0u8; name_len];
            cursor.read_exact(&mut name_bytes)?;
            let name = String::from_utf8(name_bytes)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

            dynamic_fields.push(DynamicFieldEntry {
                kind,
                element_tag: tags[0],
                key_tag: tags[1],
                value_tag: tags[2],
                name,
            });
        }

        entries.push(FieldBlobEntry {
            type_id,
            blob_size,
            blob_alignment,
            fields,
            dynamic_fields,
        });
    }

    Ok(entries)
}

fn read_u16_le(r: &mut impl Read) -> io::Result<u16> {
    let mut buf = [0u8; 2];
    r.read_exact(&mut buf)?;
    Ok(u16::from_le_bytes(buf))
}

fn read_u32_le(r: &mut impl Read) -> io::Result<u32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

fn read_u64_le(r: &mut impl Read) -> io::Result<u64> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}
