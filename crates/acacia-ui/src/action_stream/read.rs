//! Non-draining cursor reads of the retained action stream.
//!
//! A read answers with one `ActionBatch` wire message. Payload text is copied
//! out of the producing frame's arena into the message arena, so the message a
//! caller receives is self-contained and stays decodable after the frame that
//! produced it has been retired.

use acacia_core::Entity;
use acacia_ui_api::{
    AbiError, AbiType, UiActionBatch, UiActionCommand, UiActionCursor, UiActionCursorOverrun,
    UiActionDrag, UiActionEvent, UiActionPayload, UiActionPayloadData, UiActionReadError,
    UiActionReadErrorData, UiActionSelection, UiCollectionKey, UiMessageRootKind, UiMessageWriter,
    UiOptionActionReadError, UiOptionValue, UiSliceRef, UiStringRef, UiValue, UiValueData,
};

use super::UiActionStream;

impl UiActionStream {
    /// Sequence of the oldest action the stream can still serve.
    pub fn oldest_cursor(&self) -> u64 {
        self.frames
            .front()
            .map(|frame| frame.first_sequence)
            .unwrap_or(self.next_sequence)
    }

    /// Frame that produced the oldest retained action.
    pub fn oldest_frame(&self) -> u64 {
        self.frames.front().map(|frame| frame.frame).unwrap_or(0)
    }

    /// The window of sequences the stream can serve right now.
    pub(crate) fn window(&self) -> UiActionWindow {
        UiActionWindow {
            oldest: self.oldest_cursor(),
            oldest_frame: self.oldest_frame(),
            next: self.next_sequence,
        }
    }

    /// Read every retained action from `cursor` onwards, optionally narrowed
    /// to one canvas, as an `ActionBatch` wire message.
    ///
    /// The read never drains: the same cursor answers the same actions until
    /// retention retires them, and a cursor older than the retained window is
    /// answered with an explicit overrun rather than with the actions that
    /// survived.
    pub fn read(
        &self,
        cursor: UiActionCursor,
        canvas: Option<Entity>,
    ) -> Result<Vec<u8>, AbiError> {
        let records = self.frames.iter().flat_map(|frame| {
            frame
                .records
                .iter()
                .map(|record| (record.canvas, &record.event, frame.arena.as_slice()))
        });
        action_batch(self.window(), cursor, canvas, records)
    }
}

/// The sequences a reader can be served: from `oldest`, produced in
/// `oldest_frame`, up to but not including `next`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct UiActionWindow {
    pub(crate) oldest: u64,
    pub(crate) oldest_frame: u64,
    pub(crate) next: u64,
}

/// Answer a read of `records` from `cursor` as one `ActionBatch` message.
///
/// `records` are the actions `window` holds, oldest first, each with the
/// canvas that produced it and the arena its payload names. Whoever retains
/// them -- the stream itself, or a mirror of it on another thread -- answers
/// the same cursor with the same bytes.
pub(crate) fn action_batch<'a>(
    window: UiActionWindow,
    cursor: UiActionCursor,
    canvas: Option<Entity>,
    records: impl Iterator<Item = (Entity, &'a UiActionEvent, &'a [u8])>,
) -> Result<Vec<u8>, AbiError> {
    let next = UiActionCursor::new(window.next);
    if cursor.get() > window.next {
        return error_batch(cursor, next, UiActionReadErrorData::InvalidCursor);
    }
    if cursor.get() < window.oldest {
        return error_batch(
            cursor,
            next,
            UiActionReadErrorData::CursorOverrun(UiActionCursorOverrun {
                oldest_available: UiActionCursor::new(window.oldest),
                oldest_frame: window.oldest_frame,
            }),
        );
    }

    let mut writer = UiMessageWriter::new(UiMessageRootKind::ActionBatch);
    let mut events = Vec::new();
    for (producer, event, arena) in records {
        if event.sequence < cursor.get() {
            continue;
        }
        if canvas.is_some_and(|wanted| wanted != producer) {
            continue;
        }
        events.push(UiActionEvent {
            payload: rewrite_payload(event.payload, arena, &mut writer)?,
            authored_id: rewrite_str(event.authored_id, arena, &mut writer)?,
            collection_key: match event.collection_key.get() {
                Some(key) => acacia_ui_api::UiOptionCollectionKey::some(rewrite_key(
                    key,
                    arena,
                    &mut writer,
                )?),
                None => acacia_ui_api::UiOptionCollectionKey::none(),
            },
            ..*event
        });
    }
    let events = writer.push_list(&events)?;
    writer.finish(&UiActionBatch {
        first_cursor: cursor,
        next_cursor: next,
        error: UiOptionActionReadError::none(),
        events,
    })
}

fn error_batch(
    first: UiActionCursor,
    next: UiActionCursor,
    error: UiActionReadErrorData,
) -> Result<Vec<u8>, AbiError> {
    UiMessageWriter::new(UiMessageRootKind::ActionBatch).finish(&UiActionBatch {
        first_cursor: first,
        next_cursor: next,
        error: UiOptionActionReadError::some(UiActionReadError::new(error)),
        events: UiSliceRef::EMPTY,
    })
}

/// Copy everything a payload names out of `arena` and into the message being
/// written, answering the payload that names the copies.
fn rewrite_payload(
    payload: UiActionPayload,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiActionPayload, AbiError> {
    let data = match payload.data()? {
        UiActionPayloadData::Text(text) => {
            UiActionPayloadData::Text(rewrite_str(text, arena, writer)?)
        }
        UiActionPayloadData::Value(value) => {
            UiActionPayloadData::Value(rewrite_value(value, arena, writer)?)
        }
        UiActionPayloadData::Selection(selection) => {
            UiActionPayloadData::Selection(UiActionSelection {
                selected_index: selection.selected_index,
                selected_keys: rewrite_keys(selection.selected_keys, arena, writer)?,
            })
        }
        UiActionPayloadData::Command(command) => UiActionPayloadData::Command(UiActionCommand {
            action: command.action,
            argument: rewrite_option_value(command.argument, arena, writer)?,
        }),
        UiActionPayloadData::Drag(drag) => UiActionPayloadData::Drag(UiActionDrag {
            value: rewrite_value(drag.value, arena, writer)?,
            ..drag
        }),
        // Every remaining variant is inline: it names no arena bytes, so the
        // encoded payload already travels whole.
        UiActionPayloadData::Mount(_)
        | UiActionPayloadData::Pointer(_)
        | UiActionPayloadData::Scroll(_)
        | UiActionPayloadData::Pan(_)
        | UiActionPayloadData::Pinch(_)
        | UiActionPayloadData::Focus(_)
        | UiActionPayloadData::PopupOpened(_)
        | UiActionPayloadData::PopupClosed(_) => return Ok(payload),
    };
    Ok(UiActionPayload::new(data))
}

fn rewrite_str(
    text: UiStringRef,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiStringRef, AbiError> {
    if text.is_empty() {
        return Ok(UiStringRef::EMPTY);
    }
    let bytes = slice(arena, text.offset, text.byte_len, "action text")?;
    let text = core::str::from_utf8(bytes).map_err(|_| AbiError::InvalidUtf8 {
        what: "action text",
    })?;
    writer.push_str(text)
}

pub(crate) fn rewrite_value(
    value: UiValue,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiValue, AbiError> {
    Ok(match value.data()? {
        UiValueData::Text(text) => {
            UiValue::new(UiValueData::Text(rewrite_str(text, arena, writer)?))
        }
        UiValueData::CollectionKey(key) => {
            UiValue::new(UiValueData::CollectionKey(rewrite_key(key, arena, writer)?))
        }
        UiValueData::CollectionKeys(keys) => UiValue::new(UiValueData::CollectionKeys(
            rewrite_keys(keys, arena, writer)?,
        )),
        _ => value,
    })
}

fn rewrite_option_value(
    value: UiOptionValue,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiOptionValue, AbiError> {
    match value.get() {
        Some(value) => Ok(UiOptionValue::some(rewrite_value(value, arena, writer)?)),
        None => Ok(UiOptionValue::none()),
    }
}

fn rewrite_key(
    key: UiCollectionKey,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiCollectionKey, AbiError> {
    Ok(UiCollectionKey {
        text: rewrite_str(key.text, arena, writer)?,
        ..key
    })
}

fn rewrite_keys(
    keys: UiSliceRef<UiCollectionKey>,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiSliceRef<UiCollectionKey>, AbiError> {
    if keys.is_empty() {
        return Ok(UiSliceRef::EMPTY);
    }
    let size = <UiCollectionKey as AbiType>::ABI_SIZE;
    let mut copied = Vec::with_capacity(keys.count() as usize);
    for index in 0..keys.count() {
        let offset = keys
            .offset()
            .checked_add(index.checked_mul(size).ok_or(AbiError::ArenaOutOfBounds {
                what: "action selection keys",
                offset: keys.offset(),
                len: size,
            })?)
            .ok_or(AbiError::ArenaOutOfBounds {
                what: "action selection keys",
                offset: keys.offset(),
                len: size,
            })?;
        let bytes = slice(arena, offset, size, "action selection keys")?;
        copied.push(rewrite_key(
            <UiCollectionKey as AbiType>::abi_read(bytes)?,
            arena,
            writer,
        )?);
    }
    writer.push_list(&copied)
}

fn slice<'a>(
    arena: &'a [u8],
    offset: u32,
    len: u32,
    what: &'static str,
) -> Result<&'a [u8], AbiError> {
    let start = offset as usize;
    let end = start
        .checked_add(len as usize)
        .ok_or(AbiError::ArenaOutOfBounds { what, offset, len })?;
    arena
        .get(start..end)
        .ok_or(AbiError::ArenaOutOfBounds { what, offset, len })
}
