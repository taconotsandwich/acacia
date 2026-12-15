use super::UIPresentationCommands;
use acacia_ui_api::{
    UICommandId, UIElementId, UILengthPercentage, UIPosition2, UIPropertyId, UIPropertyValue, UIPropertyValueData,
};

impl UIPresentationCommands {
    /// Scroll within the container's extent without moving keyboard focus.
    pub fn set_scroll_offset(&mut self, element: UIElementId, offset: [f32; 2]) -> UICommandId {
        let offset = UIPosition2 {
            x: UILengthPercentage::px(offset[0]),
            y: UILengthPercentage::px(offset[1]),
        };
        self.set_control(
            element,
            UIPropertyId::SCROLL_OFFSET,
            UIPropertyValue::new(UIPropertyValueData::Position2(offset)),
        )
    }
}
