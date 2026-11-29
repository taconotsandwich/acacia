use acacia_ui_api::{
    UiCommandId, UiElementId, UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerId,
    UiPointerType, UiUnitScalar,
};
use acacia_window::PRIMARY_WINDOW_ID;

/// The window every canvas here is placed on.
pub const WINDOW: u64 = PRIMARY_WINDOW_ID.0;

/// The pointer facts a click carries.
pub fn facts() -> UiPointerFacts {
    UiPointerFacts {
        pointer: UiPointerId::new(1),
        pointer_type: UiPointerType::Mouse,
        button: UiPointerButton::Primary,
        buttons: UiPointerButtons::EMPTY,
        window_x: 1.0,
        window_y: 2.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UiUnitScalar::ZERO,
        click_count: 1,
    }
}

/// One canonical command batch, as a managed caller writes one.
pub fn batch(
    write: impl FnOnce(
        &mut acacia_ui_api::UiMessageWriter,
    ) -> Vec<acacia_ui_api::UiPresentationCommandData>,
) -> Vec<u8> {
    let mut writer =
        acacia_ui_api::UiMessageWriter::new(acacia_ui_api::UiMessageRootKind::PresentationCommands);
    let commands: Vec<_> = write(&mut writer)
        .into_iter()
        .map(acacia_ui_api::UiPresentationCommand::new)
        .collect();
    let commands = writer.push_list(&commands).unwrap();
    writer
        .finish(&acacia_ui_api::UiPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .unwrap()
}

/// The command writing `text` as `element`'s text.
pub fn write_text(
    command: u64,
    element: UiElementId,
    text: acacia_ui_api::UiStringRef,
) -> acacia_ui_api::UiPresentationCommandData {
    acacia_ui_api::UiPresentationCommandData::TrySet(acacia_ui_api::UiCommandTargetValue {
        command: UiCommandId::new(command),
        element,
        property: acacia_ui_api::UiPropertyId::TEXT,
        value: acacia_ui_api::UiPropertyValue::new(acacia_ui_api::UiPropertyValueData::String(
            text,
        )),
    })
}

pub fn set_text(element: UiElementId, text: &str) -> Vec<u8> {
    batch(|writer| vec![write_text(3, element, writer.push_str(text).unwrap())])
}
