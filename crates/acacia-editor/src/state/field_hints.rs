//! What a field's descriptor attributes ask of its Inspector row. A C# field
//! attribute and the matching Rust `#[field(..)]` argument lower to the same
//! attribute name and arguments, so component and script fields read alike.

use acacia_api_desc::FieldDescriptor;

/// What a field's descriptor attributes ask of its Inspector rows beyond
/// their label and place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldHints {
    /// The field's `Tooltip`, shown while the pointer rests on its label;
    /// empty when it has none.
    pub tooltip: String,
}

impl FieldHints {
    /// The hints `field`'s attributes give its rows.
    pub(crate) fn of(field: &FieldDescriptor) -> Self {
        Self {
            tooltip: argument(field, "Tooltip", "text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }
    }
}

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

/// `fields` in the order their rows show: by `InspectorOrder`, lowest first,
/// a field without one at 0, and fields that tie in declaration order.
pub(crate) fn ordered<'a>(
    fields: impl IntoIterator<Item = &'a FieldDescriptor>,
) -> Vec<&'a FieldDescriptor> {
    let mut fields = fields.into_iter().collect::<Vec<_>>();
    fields.sort_by_key(|field| {
        argument(field, "InspectorOrder", "order")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
    });
    fields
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
