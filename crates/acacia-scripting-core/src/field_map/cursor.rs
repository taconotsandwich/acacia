//! Little-endian byte-cursor primitives over `Cursor<&[u8]>` used to decode
//! (and, for `write_i32`, encode) the variable-size dynamic-field wire format.
//! Bounds-checked reads return `None` past the end of the buffer.

use std::io::Cursor;

pub(crate) fn write_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn read_exact<const N: usize>(cursor: &mut Cursor<&[u8]>) -> Option<[u8; N]> {
    let pos = cursor.position() as usize;
    let data = cursor.get_ref();
    if pos.checked_add(N)? > data.len() {
        return None;
    }
    let mut bytes = [0u8; N];
    bytes.copy_from_slice(&data[pos..pos + N]);
    cursor.set_position((pos + N) as u64);
    Some(bytes)
}

pub(crate) fn read_u8(cursor: &mut Cursor<&[u8]>) -> Option<u8> {
    Some(read_exact::<1>(cursor)?[0])
}

pub(crate) fn read_i8(cursor: &mut Cursor<&[u8]>) -> Option<i8> {
    Some(read_u8(cursor)? as i8)
}

pub(crate) fn read_u16(cursor: &mut Cursor<&[u8]>) -> Option<u16> {
    Some(u16::from_le_bytes(read_exact::<2>(cursor)?))
}

pub(crate) fn read_i16(cursor: &mut Cursor<&[u8]>) -> Option<i16> {
    Some(i16::from_le_bytes(read_exact::<2>(cursor)?))
}

pub(crate) fn read_i32(cursor: &mut Cursor<&[u8]>) -> Option<i32> {
    Some(i32::from_le_bytes(read_exact::<4>(cursor)?))
}

pub(crate) fn read_u32(cursor: &mut Cursor<&[u8]>) -> Option<u32> {
    Some(u32::from_le_bytes(read_exact::<4>(cursor)?))
}

pub(crate) fn read_i64(cursor: &mut Cursor<&[u8]>) -> Option<i64> {
    Some(i64::from_le_bytes(read_exact::<8>(cursor)?))
}

pub(crate) fn read_u64(cursor: &mut Cursor<&[u8]>) -> Option<u64> {
    Some(u64::from_le_bytes(read_exact::<8>(cursor)?))
}

pub(crate) fn read_f32(cursor: &mut Cursor<&[u8]>) -> Option<f32> {
    Some(f32::from_le_bytes(read_exact::<4>(cursor)?))
}

pub(crate) fn read_f64(cursor: &mut Cursor<&[u8]>) -> Option<f64> {
    Some(f64::from_le_bytes(read_exact::<8>(cursor)?))
}
