use alloc::format;
use alloc::string::ToString;

use uuid::Uuid;

use crate::error::NodeError;

pub(super) fn validate_node_name(node_id: Uuid, name: &str) -> Result<(), NodeError> {
    crate::name::validate(name).map_err(|message| NodeError::ComponentDeserialize {
        component: "Name".to_string(),
        message: format!("node {node_id}: {message}"),
    })
}
