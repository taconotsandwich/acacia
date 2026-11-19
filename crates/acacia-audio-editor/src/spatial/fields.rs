//! The authored values of one component, as the Inspector routes give them.

use std::collections::BTreeMap;

use acacia_editor_rs::PropertyValue;
use glam::{Quat, Vec3, Vec4};

use super::handle::FieldValue;

/// A component's fields by path. A missing or differently typed field reads
/// as zero, as the descriptor's rows show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Fields(BTreeMap<String, PropertyValue>);

impl Fields {
    pub(crate) fn new(fields: impl IntoIterator<Item = (String, PropertyValue)>) -> Self {
        Self(fields.into_iter().collect())
    }

    /// The field `path` holding `value`, whatever it held. A path into a list
    /// replaces that element, and past the list's end changes nothing.
    pub(crate) fn with(mut self, path: &str, value: FieldValue) -> Self {
        let Some((list, index)) = element(path) else {
            self.0.insert(path.to_owned(), value.into());
            return self;
        };
        if let Some(PropertyValue::Array { items }) = self.0.get_mut(list)
            && let Some(item) = items.get_mut(index)
        {
            *item = value.into();
        }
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

    pub(crate) fn text(&self, path: &str) -> &str {
        match self.0.get(path) {
            Some(PropertyValue::String { value } | PropertyValue::Enum { value, .. }) => value,
            _ => "",
        }
    }

    pub(crate) fn vector(&self, path: &str) -> Vec3 {
        match self.0.get(path) {
            Some(PropertyValue::Vector3 { value }) => Vec3::from_array(value.map(|v| v as f32)),
            _ => Vec3::ZERO,
        }
    }

    /// The vectors of the list at `path`; none for a field that is no list.
    pub(crate) fn vectors(&self, path: &str) -> Vec<Vec3> {
        let Some(PropertyValue::Array { items }) = self.0.get(path) else {
            return Vec::new();
        };
        let vector = |item: &PropertyValue| match item {
            PropertyValue::Vector3 { value } => Vec3::from_array(value.map(|v| v as f32)),
            _ => Vec3::ZERO,
        };
        items.iter().map(vector).collect()
    }

    /// The unit rotation at `path`; none for a field without a length.
    pub(crate) fn quaternion(&self, path: &str) -> Quat {
        match self.0.get(path) {
            Some(PropertyValue::Quaternion { value }) => Vec4::from_array(value.map(|v| v as f32))
                .try_normalize()
                .map_or(Quat::IDENTITY, Quat::from_vec4),
            _ => Quat::IDENTITY,
        }
    }
}

/// The list and index of a path like `Positions[1]`.
fn element(path: &str) -> Option<(&str, usize)> {
    let (list, index) = path.strip_suffix(']')?.split_once('[')?;
    Some((list, index.parse().ok()?))
}
