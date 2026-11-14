//! A command batch is refused whole when a property value it carries points
//! outside the message.

use crate::abi::AbiError;
use crate::arena::{UiSliceRef, UiStringRef};
use crate::command::{
    UiCommandTargetValue, UiPresentationCommand, UiPresentationCommandData, UiPresentationCommands,
};
use crate::ids::{UiCommandId, UiElementId, UiPropertyId};
use crate::message::{UiMessage, UiMessageRootKind, UiMessageWriter};
use crate::style::{UiPropertyValue, UiPropertyValueData, UiRange};
use crate::value::UiCollectionKey;

/// A reference no arena these tests write reaches.
const OUTSIDE: UiStringRef = UiStringRef {
    offset: 1 << 20,
    byte_len: 4,
};

/// One batch setting a property to the value `build` writes into the arena.
fn set(build: impl FnOnce(&mut UiMessageWriter) -> UiPropertyValueData) -> Vec<u8> {
    let mut writer = UiMessageWriter::new(UiMessageRootKind::PresentationCommands);
    let value = UiPropertyValue::new(build(&mut writer));
    let command =
        UiPresentationCommand::new(UiPresentationCommandData::TrySet(UiCommandTargetValue {
            command: UiCommandId::new(1),
            element: UiElementId::new(1, 1),
            property: UiPropertyId::TEXT,
            value,
        }));
    let commands = writer.push_list(&[command]).unwrap();
    writer
        .finish(&UiPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .unwrap()
}

fn validated(bytes: &[u8]) -> Result<usize, AbiError> {
    UiMessage::parse(bytes)?
        .presentation_commands()
        .map(|commands| commands.len())
}

#[test]
fn a_set_carrying_keys_and_ranges_inside_the_message_is_accepted() {
    let keys = set(|writer| {
        let name = writer.push_str("row").unwrap();
        let keys = [UiCollectionKey::integer(2), UiCollectionKey::text(name)];
        UiPropertyValueData::CollectionKeyList(writer.push_list(&keys).unwrap())
    });
    assert_eq!(validated(&keys), Ok(1));

    let ranges = set(|writer| {
        let class = writer.push_str("keyword").unwrap();
        let ranges = [
            UiRange {
                start: 0,
                end: 3,
                class,
            },
            UiRange {
                start: 3,
                end: 5,
                class: UiStringRef::EMPTY,
            },
        ];
        UiPropertyValueData::RangeList(writer.push_list(&ranges).unwrap())
    });
    assert_eq!(validated(&ranges), Ok(1));
}

#[test]
fn a_set_whose_key_text_leaves_the_message_is_refused() {
    let key = set(|_| UiPropertyValueData::CollectionKey(UiCollectionKey::text(OUTSIDE)));
    assert!(validated(&key).is_err());

    let keys = set(|writer| {
        let keys = [UiCollectionKey::integer(2), UiCollectionKey::text(OUTSIDE)];
        UiPropertyValueData::CollectionKeyList(writer.push_list(&keys).unwrap())
    });
    assert!(validated(&keys).is_err());
}

#[test]
fn a_set_whose_range_class_or_list_leaves_the_message_is_refused() {
    let range = set(|_| {
        UiPropertyValueData::Range(UiRange {
            start: 0,
            end: 1,
            class: OUTSIDE,
        })
    });
    assert!(validated(&range).is_err());

    let nested = set(|writer| {
        let ranges = [UiRange {
            start: 0,
            end: 1,
            class: OUTSIDE,
        }];
        UiPropertyValueData::RangeList(writer.push_list(&ranges).unwrap())
    });
    assert!(validated(&nested).is_err());

    let list = set(|_| UiPropertyValueData::RangeList(UiSliceRef::new(1 << 20, 2)));
    assert!(validated(&list).is_err());
}
