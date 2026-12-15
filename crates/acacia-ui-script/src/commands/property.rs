use super::UIPresentationCommands;
use acacia_ui_api::{
    UICommandId, UICommandTargetProperty, UICommandTargetValue, UIElementId, UIPresentationCommandData, UIPropertyId,
    UIPropertyValue,
};

impl UIPresentationCommands {
    /// Read one control property of an element.
    pub(super) fn get_control(&mut self, element: UIElementId, property: UIPropertyId) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::ReadControlProperty(UICommandTargetProperty {
                command,
                element,
                property,
            }),
        )
    }

    /// Write one control property of an element.
    pub(super) fn set_control(
        &mut self,
        element: UIElementId,
        property: UIPropertyId,
        value: UIPropertyValue,
    ) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command,
                element,
                property,
                value,
            }),
        )
    }

    /// Hand one control property of an element back to what it would be unwritten.
    pub(super) fn clear_control(&mut self, element: UIElementId, property: UIPropertyId) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::ClearControlProperty(UICommandTargetProperty {
                command,
                element,
                property,
            }),
        )
    }
}
