//! Presentation command and result rules.

use crate::abi::{AbiError, AbiType, AbiUnion, UiBool};
use crate::arena::UiStringRef;
use crate::command::{
    UiCommandError, UiCommandResult, UiCommandResultValue, UiCommandResultValueData,
    UiCommandResultValueKind, UiCommandTarget, UiCommandTargetClass, UiCommandTargetValue,
    UiCommandWindowDirection, UiPresentationCommand, UiPresentationCommandData,
    UiPresentationCommandKind,
};
use crate::geometry::UiHitTestResult;
use crate::ids::{UiCommandId, UiElementId, UiPropertyId};
use crate::navigation::UiFocusDirection;
use crate::option::{UiOptionCommandError, UiOptionElementId};
use crate::style::{UiPropertyValue, UiPropertyValueData};
use crate::value::UiValue;

fn encoded<T: AbiType>(value: &T) -> Vec<u8> {
    let mut bytes = vec![0u8; T::ABI_SIZE as usize];
    value.abi_write(&mut bytes);
    bytes
}

#[test]
fn the_command_union_covers_the_method_manifest_without_read_actions() {
    let names: Vec<&str> = <UiPresentationCommand as AbiUnion>::ABI_VARIANTS
        .iter()
        .map(|variant| variant.name)
        .collect();
    assert_eq!(names.len(), UiPresentationCommandKind::ALL.len());
    assert!(!names.contains(&"ReadActions"));
    for (kind, variant) in UiPresentationCommandKind::ALL
        .iter()
        .zip(<UiPresentationCommand as AbiUnion>::ABI_VARIANTS.iter())
    {
        assert_eq!(variant.discriminant, *kind as u32);
        assert!(variant.payload.is_some(), "{} has no payload", variant.name);
    }
}

#[test]
fn a_command_exposes_its_identity_without_decoding_its_arguments() {
    let command = UiPresentationCommand::new(UiPresentationCommandData::TrySetClass(
        UiCommandTargetClass {
            command: UiCommandId::new(41),
            element: UiElementId::new(2, 1),
            class: UiStringRef {
                offset: 64,
                byte_len: 3,
            },
            enabled: UiBool::TRUE,
        },
    ));
    assert_eq!(command.command(), Ok(UiCommandId::new(41)));
    assert_eq!(command.kind(), UiPresentationCommandKind::TrySetClass);
    assert_eq!(
        UiPresentationCommand::abi_read(&encoded(&command)),
        Ok(command)
    );
}

#[test]
fn the_widest_command_fits_the_payload_block() {
    let command =
        UiPresentationCommand::new(UiPresentationCommandData::TrySet(UiCommandTargetValue {
            command: UiCommandId::new(1),
            element: UiElementId::new(9, 2),
            property: UiPropertyId::new(7),
            value: UiPropertyValue::new(UiPropertyValueData::Integer(-3)),
        }));
    assert_eq!(
        command.active_payload_len(),
        <UiCommandTargetValue as AbiType>::ABI_SIZE as usize
    );
    assert_eq!(
        <UiPresentationCommand as AbiUnion>::ABI_PAYLOAD_SIZE,
        <UiCommandTargetValue as AbiType>::ABI_SIZE
    );
    assert_eq!(
        UiPresentationCommand::abi_read(&encoded(&command)),
        Ok(command)
    );
}

#[test]
fn commands_sharing_an_argument_shape_share_one_payload_record() {
    let target = UiCommandTarget {
        command: UiCommandId::new(3),
        element: UiElementId::new(1, 1),
    };
    for data in [
        UiPresentationCommandData::TryFocus(target),
        UiPresentationCommandData::TryClosePopup(target),
    ] {
        let command = UiPresentationCommand::new(data);
        assert_eq!(command.command(), Ok(UiCommandId::new(3)));
        assert_eq!(command.data(), Ok(data));
    }
}

#[test]
fn a_command_argument_rejects_an_unknown_enum_value() {
    let command = UiPresentationCommand::new(UiPresentationCommandData::MoveFocus(
        UiCommandWindowDirection {
            command: UiCommandId::new(2),
            window: 1,
            direction: UiFocusDirection::Next,
        },
    ));
    let mut bytes = encoded(&command);
    let direction = <UiPresentationCommand as AbiUnion>::ABI_PAYLOAD_OFFSET as usize + 16;
    bytes[direction] = 200;
    assert!(matches!(
        UiPresentationCommand::abi_read(&bytes),
        Err(AbiError::UnknownDiscriminant { .. })
    ));
}

#[test]
fn every_result_variant_round_trips() {
    let results = [
        UiCommandResultValueData::None,
        UiCommandResultValueData::Value(UiValue::integer(2)),
        UiCommandResultValueData::Element(UiElementId::new(4, 1)),
        UiCommandResultValueData::Boolean(UiBool::TRUE),
        UiCommandResultValueData::State(crate::ids::UiStateId::new(7)),
        UiCommandResultValueData::DocumentInstance(crate::ids::UiDocumentInstanceId::new(8)),
        UiCommandResultValueData::Binding(crate::binding::UiBindingReadback {
            binding: crate::ids::UiBindingId::new(6),
            value: UiValue::boolean(true),
        }),
        UiCommandResultValueData::HitTest(UiHitTestResult {
            window: 1,
            element: UiOptionElementId::none(),
            window_x: 1.0,
            window_y: 2.0,
            local_x: 0.0,
            local_y: 0.0,
        }),
        UiCommandResultValueData::Property(UiPropertyValue::new(UiPropertyValueData::Number(0.5))),
        UiCommandResultValueData::Elements(crate::arena::UiSliceRef::new(16, 2)),
    ];
    assert_eq!(results.len(), UiCommandResultValueKind::ALL.len());
    for data in results {
        let value = UiCommandResultValue::new(data);
        assert_eq!(value.data(), Ok(data));
        assert_eq!(UiCommandResultValue::abi_read(&encoded(&value)), Ok(value));
    }
}

#[test]
fn a_refused_command_carries_no_value() {
    let refused = UiCommandResult::refused(UiCommandId::new(8), UiCommandError::StaleGeneration);
    assert_eq!(refused.error.get(), Some(UiCommandError::StaleGeneration));
    assert_eq!(refused.value.kind(), UiCommandResultValueKind::None);
    assert!(UiCommandResult::abi_read(&encoded(&refused)).is_ok());

    let contradictory = UiCommandResult {
        value: UiCommandResultValue::new(UiCommandResultValueData::Boolean(UiBool::TRUE)),
        ..refused
    };
    assert!(matches!(
        UiCommandResult::abi_read(&encoded(&contradictory)),
        Err(AbiError::OutOfRange { field: "value", .. })
    ));
}

#[test]
fn a_served_command_carries_no_error() {
    let served = UiCommandResult::served(
        UiCommandId::new(9),
        UiCommandResultValue::new(UiCommandResultValueData::Element(UiElementId::new(2, 3))),
    );
    assert_eq!(served.error, UiOptionCommandError::none());
    assert_eq!(UiCommandResult::abi_read(&encoded(&served)), Ok(served));
}
