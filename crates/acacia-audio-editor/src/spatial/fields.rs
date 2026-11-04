//! The authored values of one component, as the Inspector routes give them.

use std::collections::BTreeMap;

use acacia_editor_rs::PropertyValue;

use super::handle::FieldValue;

/// A component's fields by path. A missing or differently typed field reads
/// as zero, as the descriptor's rows show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Fields(BTreeMap<String, PropertyValue>);

impl Fields {
    pub(crate) fn new(fields: impl IntoIterator<Item = (String, PropertyValue)>) -> Self {
        Self(fields.into_iter().collect())
    }

    /// The field `path` holding `value`, whatever it held.
    pub(crate) fn with(mut self, path: &str, value: FieldValue) -> Self {
        self.0.insert(path.to_owned(), value.into());
        self
    }

    pub(crate) fn scalar(&self, path: &str) -> f32 {
        match self.0.get(path) {
            Some(PropertyValue::Double { value }) => *value as f32,
            Some(PropertyValue::Int64 { value }) => *value as f32,
            _ => 0.0,
        }
    }

    pub(crate) fn flag(&self, path: &str) -> bool {
        matches!(self.0.get(path), Some(PropertyValue::Bool { value: true }))
    }
}
