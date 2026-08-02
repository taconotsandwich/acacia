//! The decode-error shape the shadow caster's hand-written codec reports.
//!
//! The lights build the same shape from `acacia_node`'s shared field
//! conversions instead; only the shadow caster, whose shape is an array of
//! points, is still decoded by hand.

use acacia_node::NodeError;

pub fn field_error(component: &str, name: &str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: format!("field '{name}' {}", message.into()),
    }
}
