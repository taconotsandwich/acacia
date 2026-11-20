use super::*;

type List<'a> = (&'a [u8], &'a [u8]);
test_access! {

#[derive(Clone, Copy)]
pub(super) struct Chunk<'a> {
    pub kind: &'a [u8],
    pub data: &'a [u8],
    pub offset: usize,
}
}

test_access! {

pub(super) struct Chunks<'a> {
    bytes: &'a [u8],
    offset: usize,
}
}

impl<'a> Chunks<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }
}

impl<'a> Iterator for Chunks<'a> {
    type Item = Result<Chunk<'a>, AudioError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.bytes.is_empty() {
            return None;
        }
        let result = (|| {
            let length = u32_at(self.bytes, 4)? as usize;
            let end = 8usize
                .checked_add(length)
                .ok_or_else(|| invalid("RIFF chunk length overflow"))?;
            let next = end
                .checked_add(length % 2)
                .ok_or_else(|| invalid("RIFF padding overflow"))?;
            if next > self.bytes.len() {
                return Err(invalid("truncated RIFF chunk or padding"));
            }
            let chunk = Chunk {
                kind: &self.bytes[..4],
                data: &self.bytes[8..end],
                offset: self.offset,
            };
            self.bytes = &self.bytes[next..];
            self.offset += next;
            Ok(chunk)
        })();
        if result.is_err() {
            self.bytes = &[];
        }
        Some(result)
    }
}

impl<'a> Chunk<'a> {
    pub fn list(self) -> Result<Option<List<'a>>, AudioError> {
        if self.kind != b"LIST" {
            return Ok(None);
        }
        let (kind, data) = self
            .data
            .split_at_checked(4)
            .ok_or_else(|| invalid("truncated RIFF list type"))?;
        Ok(Some((kind, data)))
    }
}
test_access! {

pub(super) fn set_once<'a>(slot: &mut Option<&'a [u8]>, data: &'a [u8]) -> Result<(), AudioError> {
    if slot.replace(data).is_some() {
        return Err(invalid("duplicate DLS chunk"));
    }
    Ok(())
}
}

test_access! {

pub(super) fn required(slot: Option<&[u8]>) -> Result<&[u8], AudioError> {
    slot.ok_or_else(|| invalid("DLS is missing a required chunk"))
}
}

test_access! {

pub(super) fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, AudioError> {
    let data = bytes
        .get(offset..offset.saturating_add(2))
        .ok_or_else(|| invalid("truncated DLS field"))?;
    Ok(u16::from_le_bytes(data.try_into().unwrap()))
}
}

test_access! {

pub(super) fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, AudioError> {
    let data = bytes
        .get(offset..offset.saturating_add(4))
        .ok_or_else(|| invalid("truncated DLS field"))?;
    Ok(u32::from_le_bytes(data.try_into().unwrap()))
}
}

pub(super) fn records(
    bytes: &[u8],
    minimum_header: usize,
    width: usize,
    count_offset: usize,
    limit: u32,
) -> Result<&[u8], AudioError> {
    let header = u32_at(bytes, 0)? as usize;
    let count = u32_at(bytes, count_offset)?;
    if header < minimum_header || count > limit {
        return Err(invalid("DLS record header or count is invalid"));
    }
    let end = (count as usize)
        .checked_mul(width)
        .and_then(|size| size.checked_add(header))
        .ok_or_else(|| invalid("DLS record size overflow"))?;
    bytes
        .get(header..end)
        .ok_or_else(|| invalid("truncated DLS record array"))
}
