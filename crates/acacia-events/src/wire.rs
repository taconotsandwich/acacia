//! C-ABI wire records and binary arena helpers for engine event transport.

use alloc::{string::String, vec::Vec};

use acacia_core::{AssetId, Color};
use acacia_value::{Length, LengthUnit, Value, ValueShape};
use glam::{Quat, Vec2, Vec3, Vec4};
use uuid::Uuid;

/// Flag for `acacia_events_drain`: advance the per-domain managed drain cursors
/// for each domain bit matched by `domain_mask`.
pub const DRAIN_FLAG_ADVANCE_CURSOR: u32 = 1 << 0;

/// Flag for `acacia_events_drain`: allow reading from the bound thread-local
/// presentation proxy when no ECS world pointer is active on this thread.
pub const DRAIN_FLAG_ALLOW_UI_PROXY: u32 = 1 << 1;

/// Batch status bit: caller supplied a cursor strictly beyond `next_cursor`.
pub const BATCH_STATUS_INVALID_CURSOR: u32 = 1 << 0;

/// Batch status bit: caller supplied a cursor older than `oldest_available`.
pub const BATCH_STATUS_CURSOR_OVERRUN: u32 = 1 << 1;

/// Batch status bit: caller buffer could not fit the next available event/arena.
pub const BATCH_STATUS_INSUFFICIENT_BUFFER: u32 = 1 << 2;

/// Fixed-size C-ABI wire record carrying one engine event across FFI.
///
/// Variable-length payloads (strings, contact lists, custom bytes) are stored
/// in the companion `out_arena` byte slice at `[payload_offset..payload_offset + payload_len]`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiEngineEvent {
    pub source_entity: u64,
    pub target_entity: u64,
    pub sequence: u64,
    pub frame: u64,
    pub source_id: u64,
    pub target_id: u64,
    pub subject_u64: u64,
    pub u64_aux: u64,
    pub f64_0: f64,
    pub flags: u32,
    pub u32_0: u32,
    pub u32_1: u32,
    pub u32_2: u32,
    pub u32_3: u32,
    pub f32_0: f32,
    pub f32_1: f32,
    pub f32_2: f32,
    pub f32_3: f32,
    pub f32_4: f32,
    pub f32_5: f32,
    pub f32_6: f32,
    pub f32_7: f32,
    pub payload_offset: u32,
    pub payload_len: u32,
    pub event_id: u16,
    pub phase: u8,
    pub value_shape: u8,
}

const _: () = {
    assert!(core::mem::size_of::<FfiEngineEvent>() == 136);
    assert!(core::mem::align_of::<FfiEngineEvent>() == 8);
};

/// Metadata written alongside a drained batch from `acacia_events_drain`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfiEngineEventBatchInfo {
    pub first_cursor: u64,
    pub next_cursor: u64,
    pub oldest_available: u64,
    pub oldest_frame: u64,
    pub read_count: u32,
    pub total_available: u32,
    pub arena_written: u32,
    pub status_flags: u32,
}

const _: () = {
    assert!(core::mem::size_of::<FfiEngineEventBatchInfo>() == 48);
    assert!(core::mem::align_of::<FfiEngineEventBatchInfo>() == 8);
};

/// Converts an ABI value shape byte back into [`ValueShape`].
pub const fn value_shape_from_u8(raw: u8) -> Option<ValueShape> {
    match raw {
        0 => Some(ValueShape::Bool),
        1 => Some(ValueShape::Int),
        2 => Some(ValueShape::Float),
        3 => Some(ValueShape::Vec2),
        4 => Some(ValueShape::Vec3),
        5 => Some(ValueShape::Vec4),
        6 => Some(ValueShape::Quat),
        7 => Some(ValueShape::Color),
        8 => Some(ValueShape::Length),
        9 => Some(ValueShape::Asset),
        10 => Some(ValueShape::Id),
        11 => Some(ValueShape::String),
        12 => Some(ValueShape::List),
        _ => None,
    }
}

/// Appends structured variable-length payload bytes to a frame arena buffer.
pub struct ArenaWriter<'a> {
    buf: &'a mut Vec<u8>,
    max_bytes: usize,
    start: usize,
}

impl<'a> ArenaWriter<'a> {
    /// Creates a bounded writer appending into `buf`, capped at `max_bytes`.
    pub fn new(buf: &'a mut Vec<u8>, max_bytes: usize) -> Self {
        let start = buf.len();
        Self { buf, max_bytes, start }
    }

    /// Current payload span relative to `buf` start (`(offset, len)`), or `None`
    /// if empty.
    pub fn span(&self) -> (u32, u32) {
        let len = self.buf.len().saturating_sub(self.start);
        if len == 0 {
            (0, 0)
        } else {
            (self.start as u32, len as u32)
        }
    }

    /// Rewinds anything written by this writer (used if push fails/aborts).
    pub fn rollback(self) {
        self.buf.truncate(self.start);
    }

    fn push_bytes(&mut self, bytes: &[u8]) -> bool {
        let Some(end) = self.buf.len().checked_add(bytes.len()) else {
            return false;
        };
        if end > self.max_bytes {
            return false;
        }
        self.buf.extend_from_slice(bytes);
        true
    }

    pub fn write_u8(&mut self, v: u8) -> bool {
        self.push_bytes(&[v])
    }

    pub fn write_u16(&mut self, v: u16) -> bool {
        self.push_bytes(&v.to_le_bytes())
    }

    pub fn write_u32(&mut self, v: u32) -> bool {
        self.push_bytes(&v.to_le_bytes())
    }

    pub fn write_i32(&mut self, v: i32) -> bool {
        self.push_bytes(&v.to_le_bytes())
    }

    pub fn write_u64(&mut self, v: u64) -> bool {
        self.push_bytes(&v.to_le_bytes())
    }

    pub fn write_i64(&mut self, v: i64) -> bool {
        self.push_bytes(&v.to_le_bytes())
    }

    pub fn write_f32(&mut self, v: f32) -> bool {
        self.push_bytes(&v.to_le_bytes())
    }

    pub fn write_f64(&mut self, v: f64) -> bool {
        self.push_bytes(&v.to_le_bytes())
    }

    /// Appends raw unprefixed bytes directly into this event's arena slice.
    pub fn write_bytes(&mut self, bytes: &[u8]) -> bool {
        self.push_bytes(bytes)
    }

    pub fn write_raw(&mut self, bytes: &[u8]) -> bool {
        let Ok(len) = u32::try_from(bytes.len()) else {
            return false;
        };
        self.write_u32(len) && self.push_bytes(bytes)
    }

    pub fn write_str(&mut self, text: &str) -> bool {
        self.write_raw(text.as_bytes())
    }

    pub fn write_value(&mut self, value: &Value) -> bool {
        encode_value(value, self)
    }
}

/// Cursor-based reader over an event's variable-length payload slice.
#[derive(Clone, Copy)]
pub struct ArenaReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ArenaReader<'a> {
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    pub const fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        if end > self.bytes.len() {
            return None;
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Some(slice)
    }

    pub fn read_u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    pub fn read_u16(&mut self) -> Option<u16> {
        let b: [u8; 2] = self.take(2)?.try_into().ok()?;
        Some(u16::from_le_bytes(b))
    }

    pub fn read_u32(&mut self) -> Option<u32> {
        let b: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(u32::from_le_bytes(b))
    }

    pub fn read_i32(&mut self) -> Option<i32> {
        let b: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(i32::from_le_bytes(b))
    }

    pub fn read_u64(&mut self) -> Option<u64> {
        let b: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(u64::from_le_bytes(b))
    }

    pub fn read_i64(&mut self) -> Option<i64> {
        let b: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(i64::from_le_bytes(b))
    }

    pub fn read_f32(&mut self) -> Option<f32> {
        let b: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(f32::from_le_bytes(b))
    }

    pub fn read_f64(&mut self) -> Option<f64> {
        let b: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(f64::from_le_bytes(b))
    }

    pub fn read_raw(&mut self) -> Option<&'a [u8]> {
        let len = self.read_u32()? as usize;
        self.take(len)
    }

    pub fn read_str(&mut self) -> Option<&'a str> {
        let raw = self.read_raw()?;
        core::str::from_utf8(raw).ok()
    }

    pub fn read_value(&mut self) -> Option<Value> {
        decode_value(self)
    }
}

/// Encodes any [`acacia_value::Value`] into `writer` cleanly in `no_std`.
pub fn encode_value(value: &Value, writer: &mut ArenaWriter<'_>) -> bool {
    let tag = value.shape() as u8;
    if !writer.write_u8(tag) {
        return false;
    }
    match value {
        Value::Bool(v) => writer.write_u8(u8::from(*v)),
        Value::Int(v) => writer.write_i64(*v),
        Value::Float(v) => writer.write_f64(*v),
        Value::Vec2(v) => writer.write_f32(v.x) && writer.write_f32(v.y),
        Value::Vec3(v) => writer.write_f32(v.x) && writer.write_f32(v.y) && writer.write_f32(v.z),
        Value::Vec4(v) => {
            writer.write_f32(v.x) && writer.write_f32(v.y) && writer.write_f32(v.z) && writer.write_f32(v.w)
        }
        Value::Quat(q) => {
            writer.write_f32(q.x) && writer.write_f32(q.y) && writer.write_f32(q.z) && writer.write_f32(q.w)
        }
        Value::Color(c) => {
            writer.write_f32(c.r) && writer.write_f32(c.g) && writer.write_f32(c.b) && writer.write_f32(c.a)
        }
        Value::Length(len) => {
            let unit = match len.unit {
                LengthUnit::Px => 0u8,
                LengthUnit::Percent => 1u8,
            };
            writer.write_f32(len.value) && writer.write_u8(unit)
        }
        Value::Asset(id) => writer.push_bytes(id.value().as_bytes()),
        Value::Id(id) => writer.write_u64(*id),
        Value::String(s) => writer.write_str(s),
        Value::List(items) => {
            let Ok(count) = u32::try_from(items.len()) else {
                return false;
            };
            if !writer.write_u32(count) {
                return false;
            }
            items.iter().all(|item| encode_value(item, writer))
        }
    }
}

/// Decodes a [`acacia_value::Value`] encoded with [`encode_value`].
pub fn decode_value(reader: &mut ArenaReader<'_>) -> Option<Value> {
    let shape = value_shape_from_u8(reader.read_u8()?)?;
    Some(match shape {
        ValueShape::Bool => Value::Bool(reader.read_u8()? != 0),
        ValueShape::Int => Value::Int(reader.read_i64()?),
        ValueShape::Float => Value::Float(reader.read_f64()?),
        ValueShape::Vec2 => Value::Vec2(Vec2::new(reader.read_f32()?, reader.read_f32()?)),
        ValueShape::Vec3 => Value::Vec3(Vec3::new(reader.read_f32()?, reader.read_f32()?, reader.read_f32()?)),
        ValueShape::Vec4 => Value::Vec4(Vec4::new(
            reader.read_f32()?,
            reader.read_f32()?,
            reader.read_f32()?,
            reader.read_f32()?,
        )),
        ValueShape::Quat => Value::Quat(Quat::from_xyzw(
            reader.read_f32()?,
            reader.read_f32()?,
            reader.read_f32()?,
            reader.read_f32()?,
        )),
        ValueShape::Color => Value::Color(Color::new(
            reader.read_f32()?,
            reader.read_f32()?,
            reader.read_f32()?,
            reader.read_f32()?,
        )),
        ValueShape::Length => {
            let value = reader.read_f32()?;
            let unit = match reader.read_u8()? {
                0 => LengthUnit::Px,
                1 => LengthUnit::Percent,
                _ => return None,
            };
            Value::Length(match unit {
                LengthUnit::Px => Length::px(value),
                LengthUnit::Percent => Length::percent(value),
            })
        }
        ValueShape::Asset => {
            let bytes: [u8; 16] = reader.take(16)?.try_into().ok()?;
            Value::Asset(AssetId::from_uuid(Uuid::from_bytes(bytes)))
        }
        ValueShape::Id => Value::Id(reader.read_u64()?),
        ValueShape::String => Value::String(String::from(reader.read_str()?)),
        ValueShape::List => {
            let count = reader.read_u32()? as usize;
            let mut items = Vec::with_capacity(count.min(256));
            for _ in 0..count {
                items.push(decode_value(reader)?);
            }
            Value::List(items)
        }
    })
}
