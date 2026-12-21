use acacia_core::Entity;
use acacia_events::entity_to_u64;
use acacia_ui_api::{
    UICommandId, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIUnitScalar,
};
use acacia_window::PRIMARY_WINDOW_ID;

/// The window every canvas here is placed on.
pub const WINDOW: u64 = PRIMARY_WINDOW_ID.0;

/// The pointer facts a click carries.
pub fn facts() -> UIPointerFacts {
    UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::EMPTY,
        window_x: 1.0,
        window_y: 2.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UIUnitScalar::ZERO,
        click_count: 1,
    }
}

/// One canonical command batch, as a managed caller writes one.
pub fn batch(
    write: impl FnOnce(&mut acacia_ui_api::UIMessageWriter) -> Vec<acacia_ui_api::UIPresentationCommandData>,
) -> Vec<u8> {
    let mut writer = acacia_ui_api::UIMessageWriter::new(acacia_ui_api::UIMessageRootKind::PresentationCommands);
    let commands: Vec<_> = write(&mut writer)
        .into_iter()
        .map(acacia_ui_api::UIPresentationCommand::new)
        .collect();
    let commands = writer.push_list(&commands).unwrap();
    writer
        .finish(&acacia_ui_api::UIPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .unwrap()
}

/// The command writing `text` as `element`'s text.
pub fn write_text(
    command: u64,
    element: Entity,
    text: acacia_ui_api::UIStringRef,
) -> acacia_ui_api::UIPresentationCommandData {
    acacia_ui_api::UIPresentationCommandData::WriteControlProperty(acacia_ui_api::UICommandTargetValue {
        command: UICommandId::new(command),
        element: entity_to_u64(element),
        property: acacia_ui_api::UIPropertyId::TEXT,
        value: acacia_ui_api::UIPropertyValue::new(acacia_ui_api::UIPropertyValueData::String(text)),
    })
}

pub fn set_text(element: Entity, text: &str) -> Vec<u8> {
    batch(|writer| vec![write_text(3, element, writer.push_str(text).unwrap())])
}
