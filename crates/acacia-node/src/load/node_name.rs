fn validate_node_name(node_id: Uuid, name: &str) -> Result<(), NodeError> {
    if name.is_empty() {
        return Ok(());
    }
    if name == "." || name == ".." {
        return Err(NodeError::ComponentDeserialize {
            component: "Name".to_string(),
            message: format!("node {node_id}: name cannot be '.' or '..'"),
        });
    }
    if name.chars().any(char::is_control) {
        return Err(NodeError::ComponentDeserialize {
            component: "Name".to_string(),
            message: format!("node {node_id}: name cannot contain control characters"),
        });
    }
    const DISALLOWED_NAME_CHARS: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    if name
        .chars()
        .any(|character| DISALLOWED_NAME_CHARS.contains(&character))
    {
        return Err(NodeError::ComponentDeserialize {
            component: "Name".to_string(),
            message: format!("node {node_id}: name contains a reserved character"),
        });
    }
    if name.len() > 256 {
        return Err(NodeError::ComponentDeserialize {
            component: "Name".to_string(),
            message: format!("node {node_id}: name cannot exceed 256 characters"),
        });
    }
    Ok(())
}
