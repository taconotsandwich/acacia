use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCommandId, UiCommandTargetProperty, UiCommandTargetValue, UiElementId, UiPresentationCommandData, UiPropertyId,
    UiPropertyValue,
};

impl UiPresentationCommands {
    /// Read one control property of an element.
    pub(super) fn get_control(&mut self, element: UiElementId, property: UiPropertyId) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::ReadControlProperty(UiCommandTargetProperty {
                command,
                element,
                property,
            }),
        )
    }

    /// Write one control property of an element.
    pub(super) fn set_control(
        &mut self,
        element: UiElementId,
        property: UiPropertyId,
        value: UiPropertyValue,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::WriteControlProperty(UiCommandTargetValue {
                command,
                element,
                property,
                value,
            }),
        )
    }

    /// Hand one control property of an element back to what it would be unwritten.
    pub(super) fn clear_control(&mut self, element: UiElementId, property: UiPropertyId) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::ClearControlProperty(UiCommandTargetProperty {
                command,
                element,
                property,
            }),
        )
    }
}
