//! A command batch is refused whole when a property value or selector it
//! carries points outside the message.

use crate::abi::AbiError;
use crate::arena::{UiSliceRef, UiStringRef};
use crate::command::{
    UiCommandFindAll, UiCommandStateName, UiCommandTargetMaterialProperty, UiCommandTargetMaterialValue,
    UiCommandTargetValue, UiPresentationCommand, UiPresentationCommandData, UiPresentationCommands,
};
use crate::ids::{UiCommandId, UiDocumentInstanceId, UiElementId, UiPropertyId};
use crate::message::{UI_ABI_MAX_COMMAND_COUNT, UiMessage, UiMessageRootKind, UiMessageWriter};
use crate::style::{
    UiClipPath, UiClipPathData, UiClipPolygon, UiFillRule, UiPosition2, UiPropertyValue, UiPropertyValueData, UiRange,
};
use crate::value::{UiCollectionKey, UiValue};

/// A reference no arena these tests write reaches.
const OUTSIDE: UiStringRef = UiStringRef {
    offset: 1 << 20,
    byte_len: 4,
};

/// One batch holding the command `build` writes into the arena.
fn batch(build: impl FnOnce(&mut UiMessageWriter) -> UiPresentationCommandData) -> Vec<u8> {
    let mut writer = UiMessageWriter::new(UiMessageRootKind::PresentationCommands);
    let command = UiPresentationCommand::new(build(&mut writer));
    let commands = writer.push_list(&[command]).unwrap();
    writer
        .finish(&UiPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .unwrap()
}

/// One batch setting a property to the value `build` writes into the arena.
fn set(build: impl FnOnce(&mut UiMessageWriter) -> UiPropertyValueData) -> Vec<u8> {
    batch(|writer| {
        UiPresentationCommandData::TrySet(UiCommandTargetValue {
            command: UiCommandId::new(1),
            element: UiElementId::new(1, 1),
            property: UiPropertyId::TEXT,
            value: UiPropertyValue::new(build(writer)),
        })
    })
}

/// One batch finding every element that matches the selector `build` writes.
fn find_all(build: impl FnOnce(&mut UiMessageWriter) -> UiStringRef) -> Vec<u8> {
    batch(|writer| {
        UiPresentationCommandData::FindAll(UiCommandFindAll {
            command: UiCommandId::new(1),
            document_instance: UiDocumentInstanceId::new(1),
            selector: build(writer),
        })
    })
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

#[test]
fn a_find_all_whose_selector_leaves_the_message_is_refused() {
    let inside = find_all(|writer| writer.push_str(".row > label").unwrap());
    assert_eq!(validated(&inside), Ok(1));

    let outside = find_all(|_| OUTSIDE);
    assert!(validated(&outside).is_err());
}

#[test]
fn a_material_property_command_whose_name_or_value_leaves_the_message_is_refused() {
    let valid_set = batch(|writer| {
        let property = writer.push_str("tint").unwrap();
        let label = writer.push_str("albedo").unwrap();
        UiPresentationCommandData::TrySetMaterialProperty(UiCommandTargetMaterialValue {
            command: UiCommandId::new(1),
            element: UiElementId::new(1, 1),
            property,
            value: UiValue::text(label),
        })
    });
    assert_eq!(validated(&valid_set), Ok(1));

    let bad_name = batch(|_| {
        UiPresentationCommandData::TryGetMaterialProperty(UiCommandTargetMaterialProperty {
            command: UiCommandId::new(1),
            element: UiElementId::new(1, 1),
            property: OUTSIDE,
        })
    });
    assert!(validated(&bad_name).is_err());

    let bad_clear = batch(|_| {
        UiPresentationCommandData::TryClearMaterialProperty(UiCommandTargetMaterialProperty {
            command: UiCommandId::new(1),
            element: UiElementId::new(1, 1),
            property: OUTSIDE,
        })
    });
    assert!(validated(&bad_clear).is_err());

    let bad_value = batch(|writer| {
        let property = writer.push_str("label").unwrap();
        UiPresentationCommandData::TrySetMaterialProperty(UiCommandTargetMaterialValue {
            command: UiCommandId::new(1),
            element: UiElementId::new(1, 1),
            property,
            value: UiValue::text(OUTSIDE),
        })
    });
    assert!(validated(&bad_value).is_err());
}

#[test]
fn a_resolve_state_whose_name_leaves_the_message_is_refused() {
    let inside = batch(|writer| {
        UiPresentationCommandData::ResolveState(UiCommandStateName {
            command: UiCommandId::new(1),
            name: writer.push_str("hover").unwrap(),
        })
    });
    assert_eq!(validated(&inside), Ok(1));

    let outside = batch(|_| {
        UiPresentationCommandData::ResolveState(UiCommandStateName {
            command: UiCommandId::new(1),
            name: OUTSIDE,
        })
    });
    assert!(validated(&outside).is_err());
}

#[test]
fn a_set_whose_clip_polygon_leaves_the_message_is_refused() {
    let polygon = |points| {
        UiPropertyValueData::ClipPath(UiClipPath::new(UiClipPathData::Polygon(UiClipPolygon {
            points,
            fill_rule: UiFillRule::EvenOdd,
        })))
    };
    let inside = set(|writer| {
        let points = [UiPosition2::ZERO, UiPosition2::ZERO, UiPosition2::ZERO];
        polygon(writer.push_list(&points).unwrap())
    });
    assert_eq!(validated(&inside), Ok(1));

    let outside = set(|_| polygon(UiSliceRef::new(1 << 20, 3)));
    assert!(validated(&outside).is_err());
}

/// One batch of `count` commands, each with an identity of its own.
fn many(count: u64) -> Vec<u8> {
    let mut writer = UiMessageWriter::new(UiMessageRootKind::PresentationCommands);
    let each: Vec<UiPresentationCommand> = (1..=count)
        .map(|id| {
            UiPresentationCommand::new(UiPresentationCommandData::FindAll(UiCommandFindAll {
                command: UiCommandId::new(id),
                document_instance: UiDocumentInstanceId::new(1),
                selector: UiStringRef::EMPTY,
            }))
        })
        .collect();
    let commands = writer.push_list(&each).unwrap();
    writer
        .finish(&UiPresentationCommands {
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
        Err(AbiError::LimitExceeded {
            what: "commands",
            count: limit + 1,
            limit: UI_ABI_MAX_COMMAND_COUNT,
        })
    );
}
