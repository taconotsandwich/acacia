use acacia_ui_api::{
    AbiDecodeError, AbiType, UIActionCommand, UIActionDrag, UIActionPayload, UIActionPayloadData, UICollectionKey,
    UIOptionValue, UISliceRef, UIStringRef, UIValue, UIValueData,
};

use super::UI_ACTION_FRAME_ARENA_BYTES;

#[derive(Default)]
pub(super) struct LocalArena {
    pub(super) bytes: Vec<u8>,
}

impl LocalArena {
    pub(super) fn push_str(&mut self, text: &str) -> Option<UIStringRef> {
        if text.is_empty() {
            return Some(UIStringRef::EMPTY);
        }
        let end = self.bytes.len().checked_add(text.len())?;
        if end > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        let offset = self.bytes.len() as u32;
        self.bytes.extend_from_slice(text.as_bytes());
        Some(UIStringRef {
            offset,
            byte_len: text.len() as u32,
        })
    }

    pub(super) fn push_slice<T: AbiType>(&mut self, values: &[T]) -> Option<UISliceRef<T>> {
        if values.is_empty() {
            return Some(UISliceRef::EMPTY);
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
        Some(UISliceRef::new(start as u32, values.len() as u32))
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

pub(super) fn slice_str(arena: &[u8], text: UIStringRef) -> Result<&str, AbiDecodeError> {
    if text.is_empty() {
        return Ok("");
    }
    let bytes = slice_bytes(arena, text.offset, text.byte_len, "action text")?;
    core::str::from_utf8(bytes).map_err(|_| AbiDecodeError::InvalidUtf8 { what: "action text" })
}

pub(super) fn copy_collection_key(
    key: UICollectionKey,
    source: &[u8],
    out: &mut LocalArena,
) -> Option<UICollectionKey> {
    let text = match slice_str(source, key.text) {
        Ok(s) => out.push_str(s)?,
        Err(_) => return None,
    };
    Some(UICollectionKey { text, ..key })
}

fn copy_value(value: UIValue, source: &[u8], out: &mut LocalArena) -> Option<UIValue> {
    let data = value.data().ok()?;
    Some(match data {
        UIValueData::Text(text) => {
            let s = slice_str(source, text).ok()?;
            UIValue::new(UIValueData::Text(out.push_str(s)?))
        }
        UIValueData::CollectionKey(key) => {
            UIValue::new(UIValueData::CollectionKey(copy_collection_key(key, source, out)?))
        }
        UIValueData::CollectionKeys(keys) => {
            if keys.is_empty() {
                UIValue::new(UIValueData::CollectionKeys(UISliceRef::EMPTY))
            } else {
                let size = <UICollectionKey as AbiType>::ABI_SIZE;
                let mut copied = Vec::with_capacity(keys.count() as usize);
                for index in 0..keys.count() {
                    let offset = keys.offset().checked_add(index.checked_mul(size)?)?;
                    let bytes = slice_bytes(source, offset, size, "action selection keys").ok()?;
                    let key = <UICollectionKey as AbiType>::abi_read(bytes).ok()?;
                    copied.push(copy_collection_key(key, source, out)?);
                }
                UIValue::new(UIValueData::CollectionKeys(out.push_slice(&copied)?))
            }
        }
        _ => value,
    })
}

pub(super) fn copy_payload(payload: UIActionPayload, source: &[u8], out: &mut LocalArena) -> Option<UIActionPayload> {
    let data = match payload.data().ok()? {
        UIActionPayloadData::Value(value) => UIActionPayloadData::Value(copy_value(value, source, out)?),
        UIActionPayloadData::Command(command) => UIActionPayloadData::Command(UIActionCommand {
            action: command.action,
            argument: match command.argument.get() {
                Some(v) => UIOptionValue::some(copy_value(v, source, out)?),
                None => UIOptionValue::none(),
            },
        }),
        UIActionPayloadData::Drag(drag) => UIActionPayloadData::Drag(UIActionDrag {
            value: copy_value(drag.value, source, out)?,
            ..drag
        }),
        UIActionPayloadData::None
        | UIActionPayloadData::Mount(_)
        | UIActionPayloadData::Pointer(_)
        | UIActionPayloadData::Scroll(_)
        | UIActionPayloadData::Pinch(_)
        | UIActionPayloadData::Focus(_)
        | UIActionPayloadData::Popup(_)
        | UIActionPayloadData::Wheel(_) => return Some(payload),
    };
    Some(UIActionPayload::new(data))
}
