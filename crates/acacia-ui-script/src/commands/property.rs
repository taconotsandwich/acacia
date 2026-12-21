use acacia_core::Entity;
use acacia_events::entity_to_u64;
use acacia_ui_api::{
    UICommandId, UICommandTargetProperty, UICommandTargetValue, UIPresentationCommandData, UIPropertyId,
    UIPropertyValue,
};

use super::UIPresentationCommands;

impl UIPresentationCommands {
    /// Read one control property of an element.
    pub(super) fn get_control(&mut self, element: Entity, property: UIPropertyId) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::ReadControlProperty(UICommandTargetProperty {
                command,
                element: entity_to_u64(element),
                property,
            }),
        )
    }

    /// Write one control property of an element.
    pub(super) fn set_control(
        &mut self,
        element: Entity,
        property: UIPropertyId,
        value: UIPropertyValue,
    ) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command,
                element: entity_to_u64(element),
                property,
                value,
            }),
        )
    }

    /// Hand one control property of an element back to what it would be unwritten.
    pub(super) fn clear_control(&mut self, element: Entity, property: UIPropertyId) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::ClearControlProperty(UICommandTargetProperty {
                command,
                element: entity_to_u64(element),
                property,
            }),
        )
    }
}
