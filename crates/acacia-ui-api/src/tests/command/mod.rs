//! Presentation command and result rules.

use crate::abi::{AbiDecodeError, AbiType, AbiUnion, UIBool};
use crate::arena::UIStringRef;
use crate::command::{
    UICommandError, UICommandResult, UICommandResultValue, UICommandResultValueData, UICommandResultValueKind,
    UICommandTarget, UICommandTargetClass, UICommandTargetValue, UICommandWindowDirection, UIPresentationCommand,
    UIPresentationCommandData, UIPresentationCommandKind,
};
use crate::geometry::UIPresentationHit;
use crate::ids::{UICommandId, UIElementId, UIPropertyId};
use crate::navigation::UIFocusDirection;
use crate::option::{UIOptionCommandError, UIOptionElementId};
use crate::style::{UIPropertyValue, UIPropertyValueData};
use crate::value::UIValue;

fn encoded<T: AbiType>(value: &T) -> Vec<u8> {
    let mut bytes = vec![0u8; T::ABI_SIZE as usize];
    value.abi_write(&mut bytes);
    bytes
}

#[test]
fn the_command_union_covers_the_method_manifest_without_read_actions() {
    let names: Vec<&str> = <UIPresentationCommand as AbiUnion>::ABI_VARIANTS
        .iter()
        .map(|variant| variant.name)
        .collect();
    assert_eq!(names.len(), UIPresentationCommandKind::ALL.len());
    assert!(!names.contains(&"ReadActions"));
    for (kind, variant) in UIPresentationCommandKind::ALL
        .iter()
        .zip(<UIPresentationCommand as AbiUnion>::ABI_VARIANTS.iter())
    {
        assert_eq!(variant.discriminant, *kind as u32);
        assert!(variant.payload.is_some(), "{} has no payload", variant.name);
    }
}

#[test]
fn a_command_exposes_its_identity_without_decoding_its_arguments() {
    let command = UIPresentationCommand::new(UIPresentationCommandData::TrySetClass(UICommandTargetClass {
        command: UICommandId::new(41),
        element: UIElementId::new(2, 1),
        class: UIStringRef {
            offset: 64,
            byte_len: 3,
        },
        enabled: UIBool::TRUE,
    }));
    assert_eq!(command.command(), Ok(UICommandId::new(41)));
    assert_eq!(command.kind(), UIPresentationCommandKind::TrySetClass);
    assert_eq!(UIPresentationCommand::abi_read(&encoded(&command)), Ok(command));
}

#[test]
fn the_widest_command_fits_the_payload_block() {
    let command = UIPresentationCommand::new(UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
        command: UICommandId::new(1),
        element: UIElementId::new(9, 2),
        property: UIPropertyId::VALUE,
        value: UIPropertyValue::new(UIPropertyValueData::Integer(-3)),
    }));
    assert_eq!(
        command.active_payload_len(),
        <UICommandTargetValue as AbiType>::ABI_SIZE as usize
    );
    assert_eq!(
        <UIPresentationCommand as AbiUnion>::ABI_PAYLOAD_SIZE,
        <UICommandTargetValue as AbiType>::ABI_SIZE
    );
    assert_eq!(UIPresentationCommand::abi_read(&encoded(&command)), Ok(command));
}

#[test]
fn commands_sharing_an_argument_shape_share_one_payload_record() {
    let target = UICommandTarget {
        command: UICommandId::new(3),
        element: UIElementId::new(1, 1),
    };
    for data in [
        UIPresentationCommandData::TryFocus(target),
        UIPresentationCommandData::TryClosePopup(target),
    ] {
        let command = UIPresentationCommand::new(data);
        assert_eq!(command.command(), Ok(UICommandId::new(3)));
        assert_eq!(command.data(), Ok(data));
    }
}

#[test]
fn a_command_argument_rejects_an_unknown_enum_value() {
    let command = UIPresentationCommand::new(UIPresentationCommandData::MoveFocus(UICommandWindowDirection {
        command: UICommandId::new(2),
        window: 1,
        direction: UIFocusDirection::Next,
    }));
    let mut bytes = encoded(&command);
    let direction = <UIPresentationCommand as AbiUnion>::ABI_PAYLOAD_OFFSET as usize + 16;
    bytes[direction] = 200;
    assert!(matches!(
        UIPresentationCommand::abi_read(&bytes),
        Err(AbiDecodeError::UnknownDiscriminant { .. })
    ));
}

#[test]
fn every_result_variant_round_trips() {
    let results = [
        UICommandResultValueData::None,
        UICommandResultValueData::Value(UIValue::integer(2)),
        UICommandResultValueData::Element(UIElementId::new(4, 1)),
        UICommandResultValueData::Boolean(UIBool::TRUE),
        UICommandResultValueData::State(crate::ids::UIStateId::new(7)),
        UICommandResultValueData::DocumentInstance(crate::ids::UIDocumentInstanceId::new(8)),
        UICommandResultValueData::Binding(crate::binding::UIBindingReadback {
            binding: crate::ids::UIBindingId::new(6),
            value: UIValue::boolean(true),
        }),
        UICommandResultValueData::HitTest(UIPresentationHit {
            window: 1,
            element: UIOptionElementId::none(),
            window_x: 1.0,
            window_y: 2.0,
            local_x: 0.0,
            local_y: 0.0,
        }),
        UICommandResultValueData::Property(UIPropertyValue::new(UIPropertyValueData::Number(0.5))),
        UICommandResultValueData::Elements(crate::arena::UISliceRef::new(16, 2)),
        UICommandResultValueData::Listener(crate::ids::UIListenerId::new(11)),
    ];
    assert_eq!(results.len(), UICommandResultValueKind::ALL.len());
    for data in results {
        let value = UICommandResultValue::new(data);
        assert_eq!(value.data(), Ok(data));
        assert_eq!(UICommandResultValue::abi_read(&encoded(&value)), Ok(value));
    }
}

#[test]
fn a_refused_command_carries_no_value() {
    let refused = UICommandResult::refused(UICommandId::new(8), UICommandError::StaleGeneration);
    assert_eq!(refused.error.get(), Some(UICommandError::StaleGeneration));
    assert_eq!(refused.value.kind(), UICommandResultValueKind::None);
    assert!(UICommandResult::abi_read(&encoded(&refused)).is_ok());

    let contradictory = UICommandResult {
        value: UICommandResultValue::new(UICommandResultValueData::Boolean(UIBool::TRUE)),
        ..refused
    };
    assert!(matches!(
        UICommandResult::abi_read(&encoded(&contradictory)),
        Err(AbiDecodeError::OutOfRange { field: "value", .. })
    ));
}

#[test]
fn a_served_command_carries_no_error() {
    let served = UICommandResult::served(
        UICommandId::new(9),
        UICommandResultValue::new(UICommandResultValueData::Element(UIElementId::new(2, 3))),
    );
    assert_eq!(served.error, UIOptionCommandError::none());
    assert_eq!(UICommandResult::abi_read(&encoded(&served)), Ok(served));
}
