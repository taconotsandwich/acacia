use acacia_core::Entity;
use acacia_ui_api::{UICommandId, UILengthPercentage, UIPosition2, UIPropertyId, UIPropertyValue, UIPropertyValueData};

use super::UIPresentationCommands;

impl UIPresentationCommands {
    /// Scroll within the container's extent without moving keyboard focus.
    pub fn set_scroll_offset(&mut self, element: Entity, offset: [f32; 2]) -> UICommandId {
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
