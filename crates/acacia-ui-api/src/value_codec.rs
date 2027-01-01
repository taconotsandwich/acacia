//! Compact validated little-endian binary codec for UI values, collection keys,
//! binding batches, collection records/diffs, text ranges, and draw items.

use crate::ids::{UIBindingId, UICollectionFieldId};
use crate::style::{UIFillRule, UITextRange};
use crate::value::{
    UIBindingWrite, UICollectionChange, UICollectionField, UICollectionKey, UICollectionRecord, UIDrawKind, UIValue,
};
use acacia_core::{Color, Vector2, Vector3, Vector4};

/// Upper bound on encoded UI binary buffers (16 MiB).
pub const MAX_CODEC_BYTES: usize = 16 * 1024 * 1024;
/// Upper bound on element count in a single encoded list.
pub const MAX_CODEC_COUNT: usize = 65_536;

/// Why encoding or decoding a UI binary payload failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UICodecError {
    #[error("UI codec payload exceeded size or count limits")]
    LimitExceeded,
    #[error("UI codec payload truncated")]
    Truncated,
    #[error("UI codec trailing bytes after payload")]
    TrailingBytes,
    #[error("UI codec encountered invalid discriminant {value} for {what}")]
    InvalidDiscriminant { what: &'static str, value: u32 },
    #[error("UI codec encountered non-finite floating-point value")]
    NonFiniteFloat,
    #[error("UI codec encountered a color outside 0 to 1")]
    ColorOutOfRange,
    #[error("UI codec encountered invalid UTF-8")]
    InvalidUtf8,
    #[error("UI codec encountered invalid byte slice range")]
    OutOfBounds,
    #[error("UI codec encountered non-zero reserved field")]
    ReservedNotZero,
}

/// Decoded `<canvas>` draw list item prior to `Color` conversion.
#[derive(Clone, Debug, PartialEq)]
pub struct UIDrawItemPayload {
    pub kind: UIDrawKind,
    pub fill_rule: UIFillRule,
    pub bounds: [f32; 4],
    pub fill: [f32; 4],
    pub stroke: [f32; 4],
    pub stroke_width: f32,
    pub font_size: f32,
    pub data: String,
}

pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Result<Self, UICodecError> {
        if bytes.len() > MAX_CODEC_BYTES {
            return Err(UICodecError::LimitExceeded);
        }
        Ok(Self { bytes, pos: 0 })
    }

    pub(crate) fn finish(self) -> Result<(), UICodecError> {
        if self.pos == self.bytes.len() {
            Ok(())
        } else {
            Err(UICodecError::TrailingBytes)
        }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], UICodecError> {
        let end = self.pos.checked_add(len).ok_or(UICodecError::Truncated)?;
        let slice = self.bytes.get(self.pos..end).ok_or(UICodecError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    pub(crate) fn read_u8(&mut self) -> Result<u8, UICodecError> {
        Ok(self.take(1)?[0])
    }

    pub(crate) fn read_bool(&mut self) -> Result<bool, UICodecError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(UICodecError::InvalidDiscriminant {
                what: "bool",
                value: u32::from(other),
            }),
        }
    }

    pub(crate) fn read_u32(&mut self) -> Result<u32, UICodecError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes")))
    }

    pub(crate) fn read_i64(&mut self) -> Result<i64, UICodecError> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().expect("8 bytes")))
    }

    pub(crate) fn read_f32(&mut self) -> Result<f32, UICodecError> {
        let v = f32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes"));
        if !v.is_finite() {
            return Err(UICodecError::NonFiniteFloat);
        }
        Ok(v)
    }

    pub(crate) fn read_f64(&mut self) -> Result<f64, UICodecError> {
        let v = f64::from_le_bytes(self.take(8)?.try_into().expect("8 bytes"));
        if !v.is_finite() {
            return Err(UICodecError::NonFiniteFloat);
        }
        Ok(v)
    }

    pub(crate) fn read_str(&mut self) -> Result<String, UICodecError> {
        let len = self.read_u32()? as usize;
        if len > MAX_CODEC_BYTES {
            return Err(UICodecError::LimitExceeded);
        }
        let raw = self.take(len)?;
        let s = core::str::from_utf8(raw).map_err(|_| UICodecError::InvalidUtf8)?;
        Ok(s.to_owned())
    }

    fn read_count(&mut self) -> Result<usize, UICodecError> {
        let count = self.read_u32()? as usize;
        if count > MAX_CODEC_COUNT {
            return Err(UICodecError::LimitExceeded);
        }
        Ok(count)
    }
}

fn push_str(out: &mut Vec<u8>, text: &str) -> Result<(), UICodecError> {
    let len = u32::try_from(text.len()).map_err(|_| UICodecError::LimitExceeded)?;
    if out.len().saturating_add(4).saturating_add(text.len()) > MAX_CODEC_BYTES {
        return Err(UICodecError::LimitExceeded);
    }
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

fn push_f32(out: &mut Vec<u8>, v: f32) -> Result<(), UICodecError> {
    if !v.is_finite() {
        return Err(UICodecError::NonFiniteFloat);
    }
    out.extend_from_slice(&v.to_le_bytes());
    Ok(())
}

fn push_f64(out: &mut Vec<u8>, v: f64) -> Result<(), UICodecError> {
    if !v.is_finite() {
        return Err(UICodecError::NonFiniteFloat);
    }
    out.extend_from_slice(&v.to_le_bytes());
    Ok(())
}

fn push_count(out: &mut Vec<u8>, count: usize) -> Result<(), UICodecError> {
    if count > MAX_CODEC_COUNT {
        return Err(UICodecError::LimitExceeded);
    }
    out.extend_from_slice(&(count as u32).to_le_bytes());
    Ok(())
}

pub(crate) fn write_key(out: &mut Vec<u8>, key: &UICollectionKey) -> Result<(), UICodecError> {
    match key {
        UICollectionKey::Integer(v) => {
            out.push(0);
            out.extend_from_slice(&v.to_le_bytes());
        }
        UICollectionKey::Text(s) => {
            out.push(1);
            push_str(out, s)?;
        }
    }
    Ok(())
}

pub(crate) fn read_key(r: &mut Reader<'_>) -> Result<UICollectionKey, UICodecError> {
    match r.read_u8()? {
        0 => Ok(UICollectionKey::Integer(r.read_i64()?)),
        1 => Ok(UICollectionKey::Text(r.read_str()?)),
        other => Err(UICodecError::InvalidDiscriminant {
            what: "UICollectionKey",
            value: u32::from(other),
        }),
    }
}

pub(crate) fn write_value(out: &mut Vec<u8>, value: &UIValue) -> Result<(), UICodecError> {
    match value {
        UIValue::None => out.push(0),
        UIValue::Boolean(b) => {
            out.push(1);
            out.push(u8::from(*b));
        }
        UIValue::Integer(v) => {
            out.push(2);
            out.extend_from_slice(&v.to_le_bytes());
        }
        UIValue::Number(v) => {
            out.push(3);
            push_f64(out, *v)?;
        }
        UIValue::Text(s) => {
            out.push(4);
            push_str(out, s)?;
        }
        UIValue::Color(c) => {
            out.push(5);
            for comp in [c.r(), c.g(), c.b(), c.a()] {
                push_f32(out, comp)?;
            }
        }
        UIValue::AssetId(id) => {
            out.push(6);
            out.extend_from_slice(acacia_core::engine::asset_id_as_bytes(id));
        }
        UIValue::CollectionKey(key) => {
            out.push(7);
            write_key(out, key)?;
        }
        UIValue::CollectionKeys(keys) => {
            out.push(8);
            push_count(out, keys.len())?;
            for key in keys {
                write_key(out, key)?;
            }
        }
        UIValue::Vec2(v) => {
            out.push(9);
            for comp in v.to_array() {
                push_f32(out, comp)?;
            }
        }
        UIValue::Vec3(v) => {
            out.push(10);
            for comp in v.to_array() {
                push_f32(out, comp)?;
            }
        }
        UIValue::Vec4(v) => {
            out.push(11);
            for comp in v.to_array() {
                push_f32(out, comp)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn read_value(r: &mut Reader<'_>) -> Result<UIValue, UICodecError> {
    match r.read_u8()? {
        0 => Ok(UIValue::None),
        1 => Ok(UIValue::Boolean(r.read_bool()?)),
        2 => Ok(UIValue::Integer(r.read_i64()?)),
        3 => Ok(UIValue::Number(r.read_f64()?)),
        4 => Ok(UIValue::Text(r.read_str()?)),
        5 => {
            let [r, g, b, a] = [r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?];
            Color::try_new(r, g, b, a)
                .map(UIValue::Color)
                .ok_or(UICodecError::ColorOutOfRange)
        }
        6 => Ok(UIValue::AssetId(acacia_core::engine::asset_id_from_bytes(
            r.take(16)?.try_into().expect("16 bytes"),
        ))),
        7 => Ok(UIValue::CollectionKey(read_key(r)?)),
        8 => {
            let count = r.read_count()?;
            let mut keys = Vec::with_capacity(count);
            for _ in 0..count {
                keys.push(read_key(r)?);
            }
            Ok(UIValue::CollectionKeys(keys))
        }
        9 => Ok(UIValue::Vec2(Vector2::new(r.read_f32()?, r.read_f32()?))),
        10 => Ok(UIValue::Vec3(Vector3::new(r.read_f32()?, r.read_f32()?, r.read_f32()?))),
        11 => Ok(UIValue::Vec4(Vector4::new(
            r.read_f32()?,
            r.read_f32()?,
            r.read_f32()?,
            r.read_f32()?,
        ))),
        other => Err(UICodecError::InvalidDiscriminant {
            what: "UIValue",
            value: u32::from(other),
        }),
    }
}

fn write_fields(out: &mut Vec<u8>, fields: &[UICollectionField]) -> Result<(), UICodecError> {
    push_count(out, fields.len())?;
    for field in fields {
        out.extend_from_slice(&field.field.value().to_le_bytes());
        write_value(out, &field.value)?;
    }
    Ok(())
}

fn read_fields(r: &mut Reader<'_>) -> Result<Vec<UICollectionField>, UICodecError> {
    let count = r.read_count()?;
    let mut fields = Vec::with_capacity(count);
    for _ in 0..count {
        let field = UICollectionFieldId::new(r.read_u32()?);
        let value = read_value(r)?;
        fields.push(UICollectionField { field, value });
    }
    Ok(fields)
}

fn write_record(out: &mut Vec<u8>, record: &UICollectionRecord) -> Result<(), UICodecError> {
    write_key(out, &record.key)?;
    match &record.parent {
        None => out.push(0),
        Some(parent) => {
            out.push(1);
            write_key(out, parent)?;
        }
    }
    write_fields(out, &record.fields)
}

fn read_record(r: &mut Reader<'_>) -> Result<UICollectionRecord, UICodecError> {
    let key = read_key(r)?;
    let parent = if r.read_bool()? { Some(read_key(r)?) } else { None };
    let fields = read_fields(r)?;
    Ok(UICollectionRecord { key, parent, fields })
}

pub fn encode_collection_key(key: &UICollectionKey) -> Result<Vec<u8>, UICodecError> {
    let mut out = Vec::new();
    write_key(&mut out, key)?;
    Ok(out)
}

pub fn decode_collection_key(bytes: &[u8]) -> Result<UICollectionKey, UICodecError> {
    let mut r = Reader::new(bytes)?;
    let key = read_key(&mut r)?;
    r.finish()?;
    Ok(key)
}

pub fn encode_collection_keys(keys: &[UICollectionKey]) -> Result<Vec<u8>, UICodecError> {
    let mut out = Vec::new();
    push_count(&mut out, keys.len())?;
    for key in keys {
        write_key(&mut out, key)?;
    }
    Ok(out)
}

pub fn decode_collection_keys(bytes: &[u8]) -> Result<Vec<UICollectionKey>, UICodecError> {
    let mut r = Reader::new(bytes)?;
    let count = r.read_count()?;
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        keys.push(read_key(&mut r)?);
    }
    r.finish()?;
    Ok(keys)
}

pub fn encode_value(value: &UIValue) -> Result<Vec<u8>, UICodecError> {
    let mut out = Vec::new();
    write_value(&mut out, value)?;
    Ok(out)
}

pub fn decode_value(bytes: &[u8]) -> Result<UIValue, UICodecError> {
    let mut r = Reader::new(bytes)?;
    let value = read_value(&mut r)?;
    r.finish()?;
    Ok(value)
}

pub fn encode_binding_writes(writes: &[UIBindingWrite]) -> Result<Vec<u8>, UICodecError> {
    let mut out = Vec::new();
    push_count(&mut out, writes.len())?;
    for write in writes {
        out.extend_from_slice(&write.binding.value().to_le_bytes());
        write_value(&mut out, &write.value)?;
    }
    Ok(out)
}

pub fn decode_binding_writes(bytes: &[u8]) -> Result<Vec<UIBindingWrite>, UICodecError> {
    let mut r = Reader::new(bytes)?;
    let count = r.read_count()?;
    let mut writes = Vec::with_capacity(count);
    for _ in 0..count {
        let binding = UIBindingId::new(r.read_u32()?);
        let value = read_value(&mut r)?;
        writes.push(UIBindingWrite { binding, value });
    }
    r.finish()?;
    Ok(writes)
}

pub fn encode_collection_records(records: &[UICollectionRecord]) -> Result<Vec<u8>, UICodecError> {
    let mut out = Vec::new();
    push_count(&mut out, records.len())?;
    for record in records {
        write_record(&mut out, record)?;
    }
    Ok(out)
}

pub fn decode_collection_records(bytes: &[u8]) -> Result<Vec<UICollectionRecord>, UICodecError> {
    let mut r = Reader::new(bytes)?;
    let count = r.read_count()?;
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        records.push(read_record(&mut r)?);
    }
    r.finish()?;
    Ok(records)
}

pub fn encode_collection_changes(changes: &[UICollectionChange]) -> Result<Vec<u8>, UICodecError> {
    let mut out = Vec::new();
    push_count(&mut out, changes.len())?;
    for change in changes {
        match change {
            UICollectionChange::Insert { record, after } => {
                out.push(0);
                match after {
                    None => out.push(0),
                    Some(after) => {
                        out.push(1);
                        write_key(&mut out, after)?;
                    }
                }
                write_record(&mut out, record)?;
            }
            UICollectionChange::Update { key, fields } => {
                out.push(1);
                write_key(&mut out, key)?;
                write_fields(&mut out, fields)?;
            }
            UICollectionChange::Move { key, after } => {
                out.push(2);
                write_key(&mut out, key)?;
                match after {
                    None => out.push(0),
                    Some(after) => {
                        out.push(1);
                        write_key(&mut out, after)?;
                    }
                }
            }
            UICollectionChange::Remove(key) => {
                out.push(3);
                write_key(&mut out, key)?;
            }
            UICollectionChange::Clear => {
                out.push(4);
            }
        }
    }
    Ok(out)
}

pub fn decode_collection_changes(bytes: &[u8]) -> Result<Vec<UICollectionChange>, UICodecError> {
    let mut r = Reader::new(bytes)?;
    let count = r.read_count()?;
    let mut changes = Vec::with_capacity(count);
    for _ in 0..count {
        let change = match r.read_u8()? {
            0 => {
                let after = if r.read_bool()? { Some(read_key(&mut r)?) } else { None };
                let record = read_record(&mut r)?;
                UICollectionChange::Insert { record, after }
            }
            1 => {
                let key = read_key(&mut r)?;
                let fields = read_fields(&mut r)?;
                UICollectionChange::Update { key, fields }
            }
            2 => {
                let key = read_key(&mut r)?;
                let after = if r.read_bool()? { Some(read_key(&mut r)?) } else { None };
                UICollectionChange::Move { key, after }
            }
            3 => UICollectionChange::Remove(read_key(&mut r)?),
            4 => UICollectionChange::Clear,
            other => {
                return Err(UICodecError::InvalidDiscriminant {
                    what: "UICollectionChange",
                    value: u32::from(other),
                });
            }
        };
        changes.push(change);
    }
    r.finish()?;
    Ok(changes)
}

pub fn encode_text_ranges(ranges: &[UITextRange]) -> Result<Vec<u8>, UICodecError> {
    let mut out = Vec::new();
    push_count(&mut out, ranges.len())?;
    for range in ranges {
        out.extend_from_slice(&range.start.to_le_bytes());
        out.extend_from_slice(&range.end.to_le_bytes());
        push_str(&mut out, &range.class)?;
    }
    Ok(out)
}

pub fn decode_text_ranges(bytes: &[u8]) -> Result<Vec<UITextRange>, UICodecError> {
    let mut r = Reader::new(bytes)?;
    let count = r.read_count()?;
    let mut ranges = Vec::with_capacity(count);
    for _ in 0..count {
        let start = r.read_u32()?;
        let end = r.read_u32()?;
        let class = r.read_str()?;
        ranges.push(UITextRange { start, end, class });
    }
    r.finish()?;
    Ok(ranges)
}

pub fn encode_draw_items(items: &[UIDrawItemPayload]) -> Result<Vec<u8>, UICodecError> {
    let mut out = Vec::new();
    push_count(&mut out, items.len())?;
    for item in items {
        out.extend_from_slice(&item.kind.to_u32().to_le_bytes());
        out.extend_from_slice(&item.fill_rule.to_u32().to_le_bytes());
        for v in item.bounds {
            push_f32(&mut out, v)?;
        }
        for v in item.fill {
            push_f32(&mut out, v)?;
        }
        for v in item.stroke {
            push_f32(&mut out, v)?;
        }
        push_f32(&mut out, item.stroke_width)?;
        push_f32(&mut out, item.font_size)?;
        push_str(&mut out, &item.data)?;
    }
    Ok(out)
}

pub fn decode_draw_items(bytes: &[u8]) -> Result<Vec<UIDrawItemPayload>, UICodecError> {
    let mut r = Reader::new(bytes)?;
    let count = r.read_count()?;
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        let raw_kind = r.read_u32()?;
        let kind = UIDrawKind::from_u32(raw_kind).ok_or(UICodecError::InvalidDiscriminant {
            what: "UIDrawKind",
            value: raw_kind,
        })?;
        let raw_rule = r.read_u32()?;
        let fill_rule = UIFillRule::from_u32(raw_rule).ok_or(UICodecError::InvalidDiscriminant {
            what: "UIFillRule",
            value: raw_rule,
        })?;
        let bounds = [r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?];
        let fill = [r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?];
        let stroke = [r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?];
        let stroke_width = r.read_f32()?;
        let font_size = r.read_f32()?;
        let data = r.read_str()?;
        items.push(UIDrawItemPayload {
            kind,
            fill_rule,
            bounds,
            fill,
            stroke,
            stroke_width,
            font_size,
            data,
        });
    }
    r.finish()?;
    Ok(items)
}

#[cfg(test)]
#[path = "tests/codec/mod.rs"]
mod tests;
