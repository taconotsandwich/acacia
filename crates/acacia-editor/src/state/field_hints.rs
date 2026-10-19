//! What a field's descriptor attributes ask of its Inspector row. A C# field
//! attribute and the matching Rust `#[field(..)]` argument lower to the same
//! attribute name and arguments, so component and script fields read alike.

use acacia_api_desc::FieldDescriptor;

/// The label a field's row shows: its `InspectorName`, else its display
/// name, else its name.
pub(crate) fn field_label(field: &FieldDescriptor) -> &str {
    argument(field, "InspectorName", "displayName")
        .and_then(serde_json::Value::as_str)
        .filter(|label| !label.is_empty())
        .unwrap_or(if field.display_name.is_empty() {
            &field.name
        } else {
            &field.display_name
        })
}

fn argument<'a>(
    field: &'a FieldDescriptor,
    attribute: &str,
    argument: &str,
) -> Option<&'a serde_json::Value> {
    field
        .attributes
        .iter()
        .find(|candidate| candidate.name == attribute)?
        .arguments
        .get(argument)
}
