//! Checked key-indexed ACL scalar track storage backed by `gidgee`.
//! Time mapping and interpolation belong to the caller; the codec never resamples authored timestamps.

use std::fmt;
use std::sync::Arc;

use gidgee::{CompressedTracksView, DecompressionContext, SampleRoundingPolicy, SliceScalarWriter};
#[cfg(any(feature = "authoring", test))]
use gidgee::{CompressionSettings, TrackArrayScalarf, TrackDescScalarf, TrackType8, compress_scalar_tracks};

pub(crate) const MAX_KEYS: usize = 1_048_576;
pub(crate) const MAX_BYTES: usize = MAX_KEYS * 16 + 128;
const MIN_BYTES: usize = 71;
const ACL_TRACKS_MAGIC: u32 = 0xac11_ac11;
const ACL_VERSION_V2_1: u16 = 10;
const ACL_VERSION_V2_2: u16 = 13;
const TAIL_SLACK_BYTES: usize = 15;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AclCodecError {
    #[error("invalid or unsupported ACL scalar key payload")]
    InvalidData,
    #[error("ACL encoding needs finite values, 1..=4 components, and 1..=1048576 keys")]
    InvalidInput,
    #[error("ACL encoding failed")]
    EncodingFailed,
}

#[derive(Clone, Debug)]
pub(crate) struct Keyframes {
    bytes: Arc<[u8]>,
    count: usize,
    components: usize,
}

impl Keyframes {
    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Self, AclCodecError> {
        let (count, components) = validate_canonical_layout(bytes).ok_or(AclCodecError::InvalidData)?;
        let view = CompressedTracksView::from_bytes(bytes, true).map_err(|_| AclCodecError::InvalidData)?;
        validate_decoded_keys(view, count, components)?;
        Ok(Self {
            bytes: Arc::from(bytes),
            count,
            components,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.count
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(crate) fn components(&self) -> usize {
        self.components
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[inline]
    pub(crate) fn key(&self, index: usize) -> Option<[f32; 4]> {
        if index >= self.count {
            return None;
        }
        let view = CompressedTracksView::from_bytes(&self.bytes, false).ok()?;
        let mut ctx = DecompressionContext::new();
        ctx.initialize(view);
        decode_key(&mut ctx, index, self.components)
    }

    #[cfg(any(feature = "authoring", test))]
    pub(crate) fn encode(values: &[[f32; 4]], components: usize, precision: f32) -> Result<Self, AclCodecError> {
        if values.is_empty()
            || values.len() > MAX_KEYS
            || !(1..=4).contains(&components)
            || !precision.is_finite()
            || precision < 0.0
            || values.iter().flatten().any(|value| !value.is_finite())
        {
            return Err(AclCodecError::InvalidInput);
        }
        let track_type = match components {
            1 => TrackType8::Float1f,
            2 => TrackType8::Float2f,
            3 => TrackType8::Float3f,
            4 => TrackType8::Float4f,
            _ => return Err(AclCodecError::InvalidInput),
        };
        let mut data = Vec::with_capacity(values.len() * components);
        for key in values {
            data.extend_from_slice(&key[..components]);
        }
        let desc = TrackDescScalarf {
            output_index: 0,
            precision,
            ..Default::default()
        };
        let tracks = TrackArrayScalarf::new(track_type, 1, values.len(), 1.0, vec![desc], data)
            .map_err(|_| AclCodecError::EncodingFailed)?;
        let settings = CompressionSettings {
            optimize_loops: false,
            ..Default::default()
        };
        let (packed, _) = compress_scalar_tracks(&tracks, &settings).map_err(|_| AclCodecError::EncodingFailed)?;
        Self::from_bytes(packed.as_bytes()).map_err(|_| AclCodecError::EncodingFailed)
    }
}

impl serde::Serialize for Keyframes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(self.as_bytes(), serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Keyframes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyframesVisitor;

        impl<'de> serde::de::Visitor<'de> for KeyframesVisitor {
            type Value = Keyframes;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a bounded byte sequence holding canonical ACL scalar keys")
            }

            fn visit_bytes<E: serde::de::Error>(self, value: &[u8]) -> Result<Self::Value, E> {
                Keyframes::from_bytes(value).map_err(serde::de::Error::custom)
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let hint = seq.size_hint().unwrap_or(0);
                if hint > MAX_BYTES {
                    return Err(serde::de::Error::custom(AclCodecError::InvalidData));
                }
                let mut bytes = Vec::with_capacity(hint.min(4096));
                while let Some(byte) = seq.next_element::<u8>()? {
                    if bytes.len() >= MAX_BYTES {
                        return Err(serde::de::Error::custom(AclCodecError::InvalidData));
                    }
                    bytes.push(byte);
                }
                Keyframes::from_bytes(&bytes).map_err(serde::de::Error::custom)
            }
        }

        deserializer.deserialize_seq(KeyframesVisitor)
    }
}

#[inline]
fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let chunk: [u8; 2] = bytes.get(offset..offset + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(chunk))
}

#[inline]
fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let chunk: [u8; 4] = bytes.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(chunk))
}

#[inline]
fn read_f32(bytes: &[u8], offset: usize) -> Option<f32> {
    Some(f32::from_bits(read_u32(bytes, offset)?))
}

/// Validates the exact canonical single-track scalar ACL layout for format versions 10 and 13
/// before any bitstream decoding runs.
fn validate_canonical_layout(bytes: &[u8]) -> Option<(usize, usize)> {
    let length = bytes.len();
    if !(MIN_BYTES..=MAX_BYTES).contains(&length) {
        return None;
    }
    if usize::try_from(read_u32(bytes, 0)?).ok()? != length
        || read_u32(bytes, 8)? != ACL_TRACKS_MAGIC
        || !matches!(read_u16(bytes, 12)?, ACL_VERSION_V2_1 | ACL_VERSION_V2_2)
        || bytes[14] != 0
        || bytes[15] > 3
        || read_u32(bytes, 16)? != 1
        || read_f32(bytes, 24)? != 1.0_f32
        || read_u32(bytes, 28)? != 0
        || read_u32(bytes, 36)? != 20
    {
        return None;
    }
    let count = usize::try_from(read_u32(bytes, 20)?).ok()?;
    if count == 0 || count > MAX_KEYS {
        return None;
    }
    let components = usize::from(bytes[15]) + 1;
    let rate = bytes[52];
    if rate > 24 {
        return None;
    }
    let bits: usize = if rate == 24 { 32 } else { usize::from(rate) };
    if usize::try_from(read_u32(bytes, 32)?).ok()? != bits.checked_mul(components)? {
        return None;
    }
    let constant_bytes = if bits == 0 { components * 4 } else { 0 };
    let range_bytes = if bits > 0 && bits < 32 { components * 8 } else { 0 };
    let animated_bits = u64::try_from(count)
        .ok()?
        .checked_mul(bits as u64)?
        .checked_mul(components as u64)?;
    let animated_bytes = usize::try_from(animated_bits.div_ceil(8)).ok()?;
    let constant_offset: usize = 56;
    let range_offset = constant_offset.checked_add(constant_bytes)?;
    let animated_offset = range_offset.checked_add(range_bytes)?;
    let expected_length = animated_offset
        .checked_add(animated_bytes)?
        .checked_add(TAIL_SLACK_BYTES)?;
    if usize::try_from(read_u32(bytes, 40)?).ok()? != constant_offset - 32
        || usize::try_from(read_u32(bytes, 44)?).ok()? != range_offset - 32
        || usize::try_from(read_u32(bytes, 48)?).ok()? != animated_offset - 32
        || length != expected_length
    {
        return None;
    }
    let mut offset = constant_offset;
    while offset < animated_offset {
        if !read_f32(bytes, offset)?.is_finite() {
            return None;
        }
        offset += 4;
    }
    Some((count, components))
}

fn validate_decoded_keys(view: CompressedTracksView<'_>, count: usize, components: usize) -> Result<(), AclCodecError> {
    let mut ctx = DecompressionContext::new();
    ctx.initialize(view);
    for index in 0..count {
        let values = decode_key(&mut ctx, index, components).ok_or(AclCodecError::InvalidData)?;
        if values[..components].iter().any(|value| !value.is_finite()) {
            return Err(AclCodecError::InvalidData);
        }
    }
    Ok(())
}

#[inline]
fn decode_key(ctx: &mut DecompressionContext<'_>, index: usize, components: usize) -> Option<[f32; 4]> {
    ctx.seek(index as f32, SampleRoundingPolicy::Floor).ok()?;
    let mut output = [0.0_f32; 4];
    ctx.decompress_tracks(&mut SliceScalarWriter::new(&mut output[..components]))
        .ok()?;
    Some(output)
}
