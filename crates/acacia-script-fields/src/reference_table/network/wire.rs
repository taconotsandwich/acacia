use std::collections::BTreeMap;
use std::mem::size_of;

use super::super::types::ReferencePayload;
use super::errors::DetachedReferenceGraphError;
use super::graph::DetachedReferenceGraphLimits;

pub(super) fn encode_payload(
    output: &mut Vec<u8>,
    payload: &ReferencePayload,
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    let fixed_length =
        u32::try_from(payload.fixed().len()).map_err(|_| DetachedReferenceGraphError::LengthOutOfRange {
            resource: "reference fixed payload",
            actual: payload.fixed().len(),
        })?;
    let dynamic_count =
        u32::try_from(payload.dynamic().len()).map_err(|_| DetachedReferenceGraphError::LengthOutOfRange {
            resource: "reference dynamic field count",
            actual: payload.dynamic().len(),
        })?;
    push_u32(output, fixed_length, limits)?;
    push_bytes(output, payload.fixed(), limits)?;
    push_u32(output, dynamic_count, limits)?;
    for (name, value) in payload.dynamic() {
        let name_length = u32::try_from(name.len()).map_err(|_| DetachedReferenceGraphError::LengthOutOfRange {
            resource: "reference dynamic field name",
            actual: name.len(),
        })?;
        let value_length = u32::try_from(value.len()).map_err(|_| DetachedReferenceGraphError::LengthOutOfRange {
            resource: "reference dynamic field payload",
            actual: value.len(),
        })?;
        push_u32(output, name_length, limits)?;
        push_bytes(output, name.as_bytes(), limits)?;
        push_u32(output, value_length, limits)?;
        push_bytes(output, value, limits)?;
    }
    Ok(())
}

pub(super) fn decode_payload(
    cursor: &mut WireCursor<'_>,
    payload_bytes: &mut usize,
    limits: DetachedReferenceGraphLimits,
) -> Result<ReferencePayload, DetachedReferenceGraphError> {
    let fixed_length = cursor.read_u32()? as usize;
    *payload_bytes = payload_bytes
        .checked_add(fixed_length)
        .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
    enforce_limit(
        "detached reference payload bytes",
        limits.max_payload_bytes,
        *payload_bytes,
    )?;
    let fixed = cursor.read_exact(fixed_length)?.to_vec();
    let dynamic_count = cursor.read_u32()? as usize;
    let minimum_dynamic_headers = dynamic_count
        .checked_mul(size_of::<u32>() * 2)
        .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
    if minimum_dynamic_headers > cursor.remaining() {
        return Err(DetachedReferenceGraphError::MalformedWire(
            "declared dynamic field count exceeds the packet body",
        ));
    }
    let mut dynamic = BTreeMap::new();
    let mut previous_name: Option<String> = None;
    for _ in 0..dynamic_count {
        let name_length = cursor.read_u32()? as usize;
        *payload_bytes = payload_bytes
            .checked_add(name_length)
            .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
        enforce_limit(
            "detached reference payload bytes",
            limits.max_payload_bytes,
            *payload_bytes,
        )?;
        let name = std::str::from_utf8(cursor.read_exact(name_length)?)
            .map_err(|_| DetachedReferenceGraphError::InvalidFieldNameUtf8)?
            .to_owned();
        if previous_name.as_ref().is_some_and(|previous| previous >= &name) {
            return Err(DetachedReferenceGraphError::NonCanonicalFieldOrder {
                previous: previous_name.unwrap_or_default(),
                next: name,
            });
        }
        let value_length = cursor.read_u32()? as usize;
        *payload_bytes = payload_bytes
            .checked_add(value_length)
            .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
        enforce_limit(
            "detached reference payload bytes",
            limits.max_payload_bytes,
            *payload_bytes,
        )?;
        let value = cursor.read_exact(value_length)?.to_vec();
        previous_name = Some(name.clone());
        dynamic.insert(name, value);
    }
    Ok(ReferencePayload::new(fixed, dynamic))
}

pub(super) fn push_u16(
    output: &mut Vec<u8>,
    value: u16,
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    push_bytes(output, &value.to_le_bytes(), limits)
}

pub(super) fn push_u32(
    output: &mut Vec<u8>,
    value: u32,
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    push_bytes(output, &value.to_le_bytes(), limits)
}

pub(super) fn push_u64(
    output: &mut Vec<u8>,
    value: u64,
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    push_bytes(output, &value.to_le_bytes(), limits)
}

pub(super) fn push_bytes(
    output: &mut Vec<u8>,
    bytes: &[u8],
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    let next_length = output
        .len()
        .checked_add(bytes.len())
        .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
    enforce_limit("detached graph wire bytes", limits.max_wire_bytes, next_length)?;
    output.extend_from_slice(bytes);
    Ok(())
}

pub(super) fn enforce_limit(
    resource: &'static str,
    limit: usize,
    actual: usize,
) -> Result<(), DetachedReferenceGraphError> {
    if actual <= limit {
        return Ok(());
    }
    Err(DetachedReferenceGraphError::LimitExceeded {
        resource,
        limit,
        actual,
    })
}

pub(super) struct WireCursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> WireCursor<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    pub(super) fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.position)
    }

    pub(super) fn read_exact(&mut self, length: usize) -> Result<&'a [u8], DetachedReferenceGraphError> {
        let end = self
            .position
            .checked_add(length)
            .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
        let bytes = self
            .bytes
            .get(self.position..end)
            .ok_or(DetachedReferenceGraphError::UnexpectedEndOfWire)?;
        self.position = end;
        Ok(bytes)
    }

    pub(super) fn read_u16(&mut self) -> Result<u16, DetachedReferenceGraphError> {
        let bytes = self.read_exact(size_of::<u16>())?;
        Ok(u16::from_le_bytes(
            bytes
                .try_into()
                .map_err(|_| DetachedReferenceGraphError::UnexpectedEndOfWire)?,
        ))
    }

    pub(super) fn read_u32(&mut self) -> Result<u32, DetachedReferenceGraphError> {
        let bytes = self.read_exact(size_of::<u32>())?;
        Ok(u32::from_le_bytes(
            bytes
                .try_into()
                .map_err(|_| DetachedReferenceGraphError::UnexpectedEndOfWire)?,
        ))
    }

    pub(super) fn read_u64(&mut self) -> Result<u64, DetachedReferenceGraphError> {
        let bytes = self.read_exact(size_of::<u64>())?;
        Ok(u64::from_le_bytes(
            bytes
                .try_into()
                .map_err(|_| DetachedReferenceGraphError::UnexpectedEndOfWire)?,
        ))
    }
}
