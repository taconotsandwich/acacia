//! The authored values of one component, as the Inspector routes give them.

use std::collections::BTreeMap;

use acacia_editor_rs::{PropertyValue, value::Value};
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
        match self.0.get(path).and_then(PropertyValue::as_value) {
            Some(Value::Float(value)) => *value as f32,
            Some(Value::Int(value)) => *value as f32,
            _ => 0.0,
        }
    }

    pub(crate) fn flag(&self, path: &str) -> bool {
        self.0.get(path).and_then(PropertyValue::as_bool) == Some(true)
    }

    pub(crate) fn text(&self, path: &str) -> &str {
        self.0.get(path).and_then(PropertyValue::as_str).unwrap_or("")
    }

    pub(crate) fn vector(&self, path: &str) -> Vec3 {
        self.0.get(path).and_then(PropertyValue::as_vec3).unwrap_or(Vec3::ZERO)
    }

    /// The vectors of the list at `path`; none for a field that is no list.
    pub(crate) fn vectors(&self, path: &str) -> Vec<Vec3> {
        let Some(items) = self.0.get(path).and_then(PropertyValue::as_items) else {
            return Vec::new();
        };
        items.iter().map(|item| item.as_vec3().unwrap_or(Vec3::ZERO)).collect()
    }

    /// The unit rotation at `path`; none for a field without a length.
    pub(crate) fn quaternion(&self, path: &str) -> Quat {
        self.0
            .get(path)
            .and_then(PropertyValue::as_quat)
            .map_or(Quat::IDENTITY, |q| {
                Vec4::from_array(q.to_array())
                    .try_normalize()
                    .map_or(Quat::IDENTITY, Quat::from_vec4)
            })
    }
}

/// The list and index of a path like `Positions[1]`.
fn element(path: &str) -> Option<(&str, usize)> {
    let (list, index) = path.strip_suffix(']')?.split_once('[')?;
    Some((list, index.parse().ok()?))
}
