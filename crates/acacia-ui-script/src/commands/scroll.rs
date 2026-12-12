use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCommandId, UiElementId, UiLengthPercentage, UiPosition2, UiPropertyId, UiPropertyValue, UiPropertyValueData,
};

impl UiPresentationCommands {
    /// Scroll within the container's extent without moving keyboard focus.
    pub fn set_scroll_offset(&mut self, element: UiElementId, offset: [f32; 2]) -> UiCommandId {
        let offset = UiPosition2 {
            x: UiLengthPercentage::px(offset[0]),
            y: UiLengthPercentage::px(offset[1]),
        };
        self.set_control(
            element,
            UiPropertyId::SCROLL_OFFSET,
            UiPropertyValue::new(UiPropertyValueData::Position2(offset)),
        )
    }
}
