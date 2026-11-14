use super::parse::read_contract_id;
use super::*;

pub(super) fn read_aggregate_layout(
    cursor: &mut io::Cursor<&[u8]>,
    contract_count: usize,
) -> io::Result<AggregateLayout> {
    let leaf_count = read_u16_le(cursor)? as usize;
    let mut leaves = Vec::with_capacity(leaf_count);
    let mut references = Vec::new();
    for _ in 0..leaf_count {
        let mut tag = [0u8; 1];
        cursor.read_exact(&mut tag)?;
        let contract_id = read_contract_id(cursor, tag[0], contract_count, "aggregate leaf")?;
        let path = read_string(cursor)?;
        let former_names = read_string_list(cursor)?;
        if let Some(contract_id) = contract_id {
            references.push((path.clone(), contract_id));
        }
        leaves.push(AggregateLeaf {
            path,
            tag: tag[0],
            former_names,
        });
    }
    Ok((leaves, references))
}

pub(super) fn read_string(r: &mut impl Read) -> io::Result<String> {
    let length = read_u16_le(r)? as usize;
    let mut bytes = vec![0u8; length];
    r.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub(super) fn read_string_list(r: &mut impl Read) -> io::Result<Vec<String>> {
    let count = read_u16_le(r)? as usize;
    (0..count).map(|_| read_string(r)).collect()
}

pub(super) fn read_u16_le(r: &mut impl Read) -> io::Result<u16> {
    let mut buf = [0u8; 2];
    r.read_exact(&mut buf)?;
    Ok(u16::from_le_bytes(buf))
}

pub(super) fn read_u32_le(r: &mut impl Read) -> io::Result<u32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

pub(super) fn read_u64_le(r: &mut impl Read) -> io::Result<u64> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}
