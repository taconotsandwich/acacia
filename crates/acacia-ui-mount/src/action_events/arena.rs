use acacia_ui_api::{
    AbiDecodeError, AbiType, UiActionCommand, UiActionDrag, UiActionPayload, UiActionPayloadData, UiCollectionKey,
    UiOptionValue, UiSliceRef, UiStringRef, UiValue, UiValueData,
};

use super::UI_ACTION_FRAME_ARENA_BYTES;

#[derive(Default)]
pub(super) struct LocalArena {
    pub(super) bytes: Vec<u8>,
}

impl LocalArena {
    pub(super) fn push_str(&mut self, text: &str) -> Option<UiStringRef> {
        if text.is_empty() {
            return Some(UiStringRef::EMPTY);
        }
        let end = self.bytes.len().checked_add(text.len())?;
        if end > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        let offset = self.bytes.len() as u32;
        self.bytes.extend_from_slice(text.as_bytes());
        Some(UiStringRef {
            offset,
            byte_len: text.len() as u32,
        })
    }

    pub(super) fn push_slice<T: AbiType>(&mut self, values: &[T]) -> Option<UiSliceRef<T>> {
        if values.is_empty() {
            return Some(UiSliceRef::EMPTY);
        }
        let align = T::ABI_ALIGN as usize;
        let start = self.bytes.len().div_ceil(align) * align;
        let size = T::ABI_SIZE as usize;
        let end = start.checked_add(values.len().checked_mul(size)?)?;
        if end > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        self.bytes.resize(end, 0);
        for (value, slot) in values.iter().zip(self.bytes[start..].chunks_exact_mut(size)) {
            value.abi_write(slot);
        }
        Some(UiSliceRef::new(start as u32, values.len() as u32))
    }
}

pub(super) fn slice_bytes<'a>(
    arena: &'a [u8],
    offset: u32,
    len: u32,
    what: &'static str,
) -> Result<&'a [u8], AbiDecodeError> {
    let start = offset as usize;
    let end = start
        .checked_add(len as usize)
        .ok_or(AbiDecodeError::ArenaOutOfBounds { what, offset, len })?;
    arena
        .get(start..end)
        .ok_or(AbiDecodeError::ArenaOutOfBounds { what, offset, len })
}

pub(super) fn slice_str(arena: &[u8], text: UiStringRef) -> Result<&str, AbiDecodeError> {
    if text.is_empty() {
        return Ok("");
    }
    let bytes = slice_bytes(arena, text.offset, text.byte_len, "action text")?;
    core::str::from_utf8(bytes).map_err(|_| AbiDecodeError::InvalidUtf8 { what: "action text" })
}

pub(super) fn copy_collection_key(
    key: UiCollectionKey,
    source: &[u8],
    out: &mut LocalArena,
) -> Option<UiCollectionKey> {
    let text = match slice_str(source, key.text) {
        Ok(s) => out.push_str(s)?,
        Err(_) => return None,
    };
    Some(UiCollectionKey { text, ..key })
}

fn copy_value(value: UiValue, source: &[u8], out: &mut LocalArena) -> Option<UiValue> {
    let data = value.data().ok()?;
    Some(match data {
        UiValueData::Text(text) => {
            let s = slice_str(source, text).ok()?;
            UiValue::new(UiValueData::Text(out.push_str(s)?))
        }
        UiValueData::CollectionKey(key) => {
            UiValue::new(UiValueData::CollectionKey(copy_collection_key(key, source, out)?))
        }
        UiValueData::CollectionKeys(keys) => {
            if keys.is_empty() {
                UiValue::new(UiValueData::CollectionKeys(UiSliceRef::EMPTY))
            } else {
                let size = <UiCollectionKey as AbiType>::ABI_SIZE;
                let mut copied = Vec::with_capacity(keys.count() as usize);
                for index in 0..keys.count() {
                    let offset = keys.offset().checked_add(index.checked_mul(size)?)?;
                    let bytes = slice_bytes(source, offset, size, "action selection keys").ok()?;
                    let key = <UiCollectionKey as AbiType>::abi_read(bytes).ok()?;
                    copied.push(copy_collection_key(key, source, out)?);
                }
                UiValue::new(UiValueData::CollectionKeys(out.push_slice(&copied)?))
            }
        }
        _ => value,
    })
}

pub(super) fn copy_payload(payload: UiActionPayload, source: &[u8], out: &mut LocalArena) -> Option<UiActionPayload> {
    let data = match payload.data().ok()? {
        UiActionPayloadData::Value(value) => UiActionPayloadData::Value(copy_value(value, source, out)?),
        UiActionPayloadData::Command(command) => UiActionPayloadData::Command(UiActionCommand {
            action: command.action,
            argument: match command.argument.get() {
                Some(v) => UiOptionValue::some(copy_value(v, source, out)?),
                None => UiOptionValue::none(),
            },
        }),
        UiActionPayloadData::Drag(drag) => UiActionPayloadData::Drag(UiActionDrag {
            value: copy_value(drag.value, source, out)?,
            ..drag
        }),
        UiActionPayloadData::None
        | UiActionPayloadData::Mount(_)
        | UiActionPayloadData::Pointer(_)
        | UiActionPayloadData::Scroll(_)
        | UiActionPayloadData::Pinch(_)
        | UiActionPayloadData::Focus(_)
        | UiActionPayloadData::Popup(_)
        | UiActionPayloadData::Wheel(_) => return Some(payload),
    };
    Some(UiActionPayload::new(data))
}
