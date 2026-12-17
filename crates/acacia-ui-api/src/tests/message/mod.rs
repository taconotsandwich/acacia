//! Envelope validation and bounds-checked arena resolution.

use crate::abi::{AbiDecodeError, AbiType, UI_ABI_SCHEMA_VERSION};
use crate::action::UIActionBatch;
use crate::arena::{UISliceRef, UIStringRef};
use crate::command::UIDirectResult;
use crate::ids::UIActionCursor;
use crate::message::{
    UI_ABI_MAX_MESSAGE_BYTES, UI_ABI_MESSAGE_ALIGN, UIAbiMessageHeader, UIMessage, UIMessageRootKind, UIMessageWriter,
};
use crate::option::UIOptionActionReadError;
use crate::value::{UICollectionKey, UICollectionKeyKind};

/// Build a `DirectResult` message whose arena holds `arena`.
fn message(arena: &[u8]) -> Vec<u8> {
    let header = UIAbiMessageHeader::new(UIMessageRootKind::DirectResult, arena.len() as u32);
    let mut bytes = vec![0u8; header.total_byte_len as usize];
    header.abi_write(&mut bytes);
    let root = UIDirectResult {
        results: UISliceRef::EMPTY,
    };
    let root_start = header.root_offset as usize;
    root.abi_write(&mut bytes[root_start..root_start + header.root_byte_len as usize]);
    let arena_start = header.arena_offset as usize;
    bytes[arena_start..arena_start + arena.len()].copy_from_slice(arena);
    bytes
}

#[test]
fn a_header_describes_a_back_to_back_root_and_arena() {
    let header = UIAbiMessageHeader::new(UIMessageRootKind::DirectResult, 16);
    assert_eq!(header.root_offset, UIAbiMessageHeader::BYTE_LEN);
    assert_eq!(header.root_byte_len, <UIDirectResult as AbiType>::ABI_SIZE);
    assert_eq!(header.arena_offset % UI_ABI_MESSAGE_ALIGN, 0);
    assert_eq!(header.total_byte_len, header.arena_offset + header.arena_byte_len);
    assert!(header.validate(header.total_byte_len as usize).is_ok());
}

#[test]
fn an_empty_arena_is_canonically_zero() {
    let header = UIAbiMessageHeader::new(UIMessageRootKind::ActionBatch, 0);
    assert_eq!(header.arena_range(), (0, 0));
    assert!(header.validate(header.total_byte_len as usize).is_ok());
}

#[test]
fn a_length_mismatch_is_rejected() {
    let header = UIAbiMessageHeader::new(UIMessageRootKind::DirectResult, 0);
    assert!(matches!(
        header.validate(header.total_byte_len as usize + 1),
        Err(AbiDecodeError::MalformedHeader { .. })
    ));
}

#[test]
fn a_message_longer_than_the_limit_is_refused_for_its_length() {
    let header = UIAbiMessageHeader::new(UIMessageRootKind::DirectResult, 0);
    let too_long = UI_ABI_MAX_MESSAGE_BYTES as usize + 1;
    assert_eq!(
        header.validate(too_long),
        Err(AbiDecodeError::LimitExceeded {
            what: "message byte length",
            count: too_long as u64,
            limit: UI_ABI_MAX_MESSAGE_BYTES,
        })
    );
}

#[test]
fn a_wrong_root_length_is_rejected() {
    let mut header = UIAbiMessageHeader::new(UIMessageRootKind::DirectResult, 0);
    header.root_byte_len += 8;
    header.total_byte_len += 8;
    assert!(matches!(
        header.validate(header.total_byte_len as usize),
        Err(AbiDecodeError::MalformedHeader { .. })
    ));
}

#[test]
fn a_root_inside_the_header_is_rejected() {
    let mut header = UIAbiMessageHeader::new(UIMessageRootKind::DirectResult, 0);
    header.root_offset = 8;
    assert!(matches!(
        header.validate(header.total_byte_len as usize),
        Err(AbiDecodeError::ArenaOutOfBounds { .. })
    ));
}

#[test]
fn a_misaligned_arena_is_rejected() {
    let mut header = UIAbiMessageHeader::new(UIMessageRootKind::DirectResult, 8);
    header.arena_offset += 4;
    header.total_byte_len += 4;
    assert!(matches!(
        header.validate(header.total_byte_len as usize),
        Err(AbiDecodeError::Misaligned { .. })
    ));
}

#[test]
fn an_overlapping_root_and_arena_are_rejected() {
    let mut header = UIAbiMessageHeader::new(UIMessageRootKind::DirectResult, 16);
    header.arena_offset = header.root_offset;
    assert!(matches!(
        header.validate(header.total_byte_len as usize),
        Err(AbiDecodeError::MalformedHeader { .. })
    ));
}

#[test]
fn a_wrong_schema_version_is_rejected() {
    let mut header = UIAbiMessageHeader::new(UIMessageRootKind::DirectResult, 0);
    let unsupported = UI_ABI_SCHEMA_VERSION + 1;
    header.schema_version = unsupported;
    let error = header
        .validate(header.total_byte_len as usize)
        .expect_err("only the current UI ABI schema is supported");
    assert_eq!(error, AbiDecodeError::UnsupportedVersion { actual: unsupported });
    assert_eq!(
        error.to_string(),
        format!(
            "UI message header: unsupported version {}; expected {UI_ABI_SCHEMA_VERSION}",
            unsupported
        )
    );
}

#[test]
fn a_message_shorter_than_its_header_is_rejected() {
    assert!(matches!(
        UIMessage::parse(&[0u8; 4]),
        Err(AbiDecodeError::MalformedHeader { .. })
    ));
}

#[test]
fn a_message_resolves_its_root_and_strings() {
    let bytes = message(b"acacia\0\0");
    let view = UIMessage::parse(&bytes).expect("the message should validate");
    assert_eq!(view.header().root_kind, UIMessageRootKind::DirectResult);
    let root: UIDirectResult = view.root().expect("the root should decode");
    assert!(root.results.is_empty());
    let text = UIStringRef {
        offset: view.header().arena_offset,
        byte_len: 6,
    };
    assert_eq!(view.string(text), Ok("acacia"));
}

#[test]
fn a_reference_leaving_the_arena_is_rejected() {
    let bytes = message(b"acacia\0\0");
    let view = UIMessage::parse(&bytes).expect("the message should validate");
    let past_the_end = UIStringRef {
        offset: view.header().arena_offset,
        byte_len: 64,
    };
    assert!(matches!(
        view.string(past_the_end),
        Err(AbiDecodeError::ArenaOutOfBounds { .. })
    ));
    let before_the_arena = UIStringRef {
        offset: view.header().root_offset,
        byte_len: 4,
    };
    assert!(matches!(
        view.string(before_the_arena),
        Err(AbiDecodeError::ArenaOutOfBounds { .. })
    ));
}

#[test]
fn invalid_utf8_is_rejected() {
    let bytes = message(&[0xff, 0xfe, 0, 0, 0, 0, 0, 0]);
    let view = UIMessage::parse(&bytes).expect("the message should validate");
    let text = UIStringRef {
        offset: view.header().arena_offset,
        byte_len: 2,
    };
    assert_eq!(view.string(text), Err(AbiDecodeError::InvalidUtf8 { what: "string" }));
}

#[test]
fn a_misaligned_list_is_rejected() {
    let mut arena = vec![0u8; 64];
    UICollectionKey::integer(4).abi_write(&mut arena[0..24]);
    let bytes = message(&arena);
    let view = UIMessage::parse(&bytes).expect("the message should validate");
    let aligned = UISliceRef::<UICollectionKey>::new(view.header().arena_offset, 1);
    assert_eq!(view.element(aligned, 0), Ok(UICollectionKey::integer(4)));
    let misaligned = UISliceRef::<UICollectionKey>::new(view.header().arena_offset + 4, 1);
    assert!(matches!(
        view.element(misaligned, 0),
        Err(AbiDecodeError::Misaligned { .. })
    ));
}

#[test]
fn reading_past_a_list_is_rejected() {
    let mut arena = vec![0u8; 64];
    UICollectionKey::integer(4).abi_write(&mut arena[0..24]);
    let bytes = message(&arena);
    let view = UIMessage::parse(&bytes).expect("the message should validate");
    let list = UISliceRef::<UICollectionKey>::new(view.header().arena_offset, 1);
    assert!(matches!(
        view.element(list, 1),
        Err(AbiDecodeError::ArenaOutOfBounds { .. })
    ));
    assert_eq!(view.list(list), Ok(vec![UICollectionKey::integer(4)]));
}

// -----------------------------------------------------------------------
// Writing
// -----------------------------------------------------------------------

#[test]
fn a_written_message_reads_back_the_text_and_lists_it_was_given() {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
    // An odd byte length, so the list that follows has to be realigned.
    let text = writer.push_str("héllo").expect("the arena has room");
    let keys = writer
        .push_list(&[
            UICollectionKey {
                kind: UICollectionKeyKind::Integer,
                integer: 7,
                text: UIStringRef::EMPTY,
            },
            UICollectionKey {
                kind: UICollectionKeyKind::Integer,
                integer: 9,
                text: UIStringRef::EMPTY,
            },
        ])
        .expect("the arena has room");
    let bytes = writer
        .finish(&UIActionBatch {
            first_cursor: UIActionCursor::new(4),
            next_cursor: UIActionCursor::new(6),
            error: UIOptionActionReadError::none(),
            events: UISliceRef::EMPTY,
        })
        .expect("a matching root writes");

    let message = UIMessage::parse(&bytes).expect("the writer emits a valid envelope");
    let batch = message.root::<UIActionBatch>().expect("the root decodes");
    assert_eq!(batch.first_cursor.value(), 4);
    assert_eq!(batch.next_cursor.value(), 6);
    assert_eq!(message.string(text).expect("the text resolves"), "héllo");
    assert_eq!(
        keys.offset() % <UICollectionKey as AbiType>::ABI_ALIGN,
        0,
        "a list is aligned even when it follows text of an odd length"
    );
    let keys = message.list(keys).expect("the list resolves");
    assert_eq!(keys.iter().map(|key| key.integer).collect::<Vec<_>>(), [7, 9]);
}

#[test]
fn an_empty_push_is_the_canonical_empty_reference_and_leaves_no_arena() {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
    assert_eq!(writer.push_str("").expect("empty text"), UIStringRef::EMPTY);
    assert_eq!(
        writer.push_list::<UICollectionKey>(&[]).expect("empty list").offset(),
        0
    );
    let bytes = writer
        .finish(&UIActionBatch {
            first_cursor: UIActionCursor::NONE,
            next_cursor: UIActionCursor::NONE,
            error: UIOptionActionReadError::none(),
            events: UISliceRef::EMPTY,
        })
        .expect("writes");
    let message = UIMessage::parse(&bytes).expect("parses");
    assert_eq!(
        message.header().arena_range(),
        (0, 0),
        "an unused arena is canonically absent"
    );
}

#[test]
fn a_root_of_the_wrong_type_is_refused_rather_than_written() {
    let error = UIMessageWriter::new(UIMessageRootKind::ActionBatch)
        .finish(&UIDirectResult {
            results: UISliceRef::EMPTY,
        })
        .expect_err("a direct result is not an action batch");
    assert!(matches!(error, AbiDecodeError::MalformedHeader { .. }));
}

#[path = "commands.rs"]
mod commands;
