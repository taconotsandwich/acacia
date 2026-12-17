//! A command batch is refused whole when a property value or selector it
//! carries points outside the message.

use crate::abi::AbiDecodeError;
use crate::arena::{UISliceRef, UIStringRef};
use crate::command::{
    UICommandFindAll, UICommandStateName, UICommandTargetValue, UIPresentationCommand, UIPresentationCommandData,
    UIPresentationCommands,
};
use crate::ids::{UICommandId, UIDocumentInstanceId, UIElementId, UIPropertyId};
use crate::message::{UI_ABI_MAX_COMMAND_COUNT, UIMessage, UIMessageRootKind, UIMessageWriter};
use crate::style::{
    UIClipPath, UIClipPathData, UIClipPolygon, UIFillRule, UIPosition2, UIPropertyValue, UIPropertyValueData,
    UITextRange,
};
use crate::value::UICollectionKey;

/// A reference no arena these tests write reaches.
const OUTSIDE: UIStringRef = UIStringRef {
    offset: 1 << 20,
    byte_len: 4,
};

/// One batch holding the command `build` writes into the arena.
fn batch(build: impl FnOnce(&mut UIMessageWriter) -> UIPresentationCommandData) -> Vec<u8> {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
    let command = UIPresentationCommand::new(build(&mut writer));
    let commands = writer.push_list(&[command]).unwrap();
    writer
        .finish(&UIPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .unwrap()
}

/// One batch setting a property to the value `build` writes into the arena.
fn set(build: impl FnOnce(&mut UIMessageWriter) -> UIPropertyValueData) -> Vec<u8> {
    batch(|writer| {
        UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
            command: UICommandId::new(1),
            element: UIElementId::new(1, 1),
            property: UIPropertyId::TEXT,
            value: UIPropertyValue::new(build(writer)),
        })
    })
}

/// One batch finding every element that matches the selector `build` writes.
fn find_all(build: impl FnOnce(&mut UIMessageWriter) -> UIStringRef) -> Vec<u8> {
    batch(|writer| {
        UIPresentationCommandData::FindAll(UICommandFindAll {
            command: UICommandId::new(1),
            document_instance: UIDocumentInstanceId::new(1),
            selector: build(writer),
        })
    })
}

fn validated(bytes: &[u8]) -> Result<usize, AbiDecodeError> {
    UIMessage::parse(bytes)?
        .presentation_commands()
        .map(|commands| commands.len())
}

#[test]
fn a_set_carrying_keys_and_ranges_inside_the_message_is_accepted() {
    let keys = set(|writer| {
        let name = writer.push_str("row").unwrap();
        let keys = [UICollectionKey::integer(2), UICollectionKey::text(name)];
        UIPropertyValueData::CollectionKeyList(writer.push_list(&keys).unwrap())
    });
    assert_eq!(validated(&keys), Ok(1));

    let ranges = set(|writer| {
        let class = writer.push_str("keyword").unwrap();
        let ranges = [
            UITextRange {
                start: 0,
                end: 3,
                class,
            },
            UITextRange {
                start: 3,
                end: 5,
                class: UIStringRef::EMPTY,
            },
        ];
        UIPropertyValueData::RangeList(writer.push_list(&ranges).unwrap())
    });
    assert_eq!(validated(&ranges), Ok(1));
}

#[test]
fn a_set_whose_key_text_leaves_the_message_is_refused() {
    let key = set(|_| UIPropertyValueData::CollectionKey(UICollectionKey::text(OUTSIDE)));
    assert!(validated(&key).is_err());

    let keys = set(|writer| {
        let keys = [UICollectionKey::integer(2), UICollectionKey::text(OUTSIDE)];
        UIPropertyValueData::CollectionKeyList(writer.push_list(&keys).unwrap())
    });
    assert!(validated(&keys).is_err());
}

#[test]
fn a_set_whose_range_class_or_list_leaves_the_message_is_refused() {
    let range = set(|_| {
        UIPropertyValueData::Range(UITextRange {
            start: 0,
            end: 1,
            class: OUTSIDE,
        })
    });
    assert!(validated(&range).is_err());

    let nested = set(|writer| {
        let ranges = [UITextRange {
            start: 0,
            end: 1,
            class: OUTSIDE,
        }];
        UIPropertyValueData::RangeList(writer.push_list(&ranges).unwrap())
    });
    assert!(validated(&nested).is_err());

    let list = set(|_| UIPropertyValueData::RangeList(UISliceRef::new(1 << 20, 2)));
    assert!(validated(&list).is_err());
}

#[test]
fn a_find_all_whose_selector_leaves_the_message_is_refused() {
    let inside = find_all(|writer| writer.push_str(".row > label").unwrap());
    assert_eq!(validated(&inside), Ok(1));

    let outside = find_all(|_| OUTSIDE);
    assert!(validated(&outside).is_err());
}

#[test]
fn a_resolve_state_whose_name_leaves_the_message_is_refused() {
    let inside = batch(|writer| {
        UIPresentationCommandData::ResolveState(UICommandStateName {
            command: UICommandId::new(1),
            name: writer.push_str("hover").unwrap(),
        })
    });
    assert_eq!(validated(&inside), Ok(1));

    let outside = batch(|_| {
        UIPresentationCommandData::ResolveState(UICommandStateName {
            command: UICommandId::new(1),
            name: OUTSIDE,
        })
    });
    assert!(validated(&outside).is_err());
}

#[test]
fn a_set_whose_clip_polygon_leaves_the_message_is_refused() {
    let polygon = |points| {
        UIPropertyValueData::ClipPath(UIClipPath::new(UIClipPathData::Polygon(UIClipPolygon {
            points,
            fill_rule: UIFillRule::EvenOdd,
        })))
    };
    let inside = set(|writer| {
        let points = [UIPosition2::ZERO, UIPosition2::ZERO, UIPosition2::ZERO];
        polygon(writer.push_list(&points).unwrap())
    });
    assert_eq!(validated(&inside), Ok(1));

    let outside = set(|_| polygon(UISliceRef::new(1 << 20, 3)));
    assert!(validated(&outside).is_err());
}

/// One batch of `count` commands, each with an identity of its own.
fn many(count: u64) -> Vec<u8> {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
    let each: Vec<UIPresentationCommand> = (1..=count)
        .map(|id| {
            UIPresentationCommand::new(UIPresentationCommandData::FindAll(UICommandFindAll {
                command: UICommandId::new(id),
                document_instance: UIDocumentInstanceId::new(1),
                selector: UIStringRef::EMPTY,
            }))
        })
        .collect();
    let commands = writer.push_list(&each).unwrap();
    writer
        .finish(&UIPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .unwrap()
}

#[test]
fn a_batch_holds_up_to_the_command_limit_and_not_one_more() {
    let limit = u64::from(UI_ABI_MAX_COMMAND_COUNT);
    assert_eq!(validated(&many(limit)), Ok(UI_ABI_MAX_COMMAND_COUNT as usize));
    assert_eq!(
        validated(&many(limit + 1)),
        Err(AbiDecodeError::LimitExceeded {
            what: "commands",
            count: limit + 1,
            limit: UI_ABI_MAX_COMMAND_COUNT,
        })
    );
}
