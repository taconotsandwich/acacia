//! The authored values of one component, as the Inspector routes give them.

use acacia_core::engine::ToGlam;
use std::collections::BTreeMap;

use acacia_editor_rs::PropertyValue;
use acacia_value::Value;
use glam::{Vec2, Vec3};

/// A component's fields by path. A missing or differently typed field reads
/// as zero, as the descriptor's rows show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Fields(BTreeMap<String, PropertyValue>);

impl Fields {
    pub(crate) fn new(fields: impl IntoIterator<Item = (String, PropertyValue)>) -> Self {
        Self(fields.into_iter().collect())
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
        self.0.get(path).and_then(PropertyValue::as_string).unwrap_or("")
    }

    pub(crate) fn vector(&self, path: &str) -> Vec3 {
        self.0.get(path).and_then(PropertyValue::as_vec3).unwrap_or(Vec3::ZERO)
    }

    pub(crate) fn vec2(&self, path: &str) -> Vec2 {
        match self.0.get(path).and_then(PropertyValue::as_value) {
            Some(Value::Vec2(v)) => v.to_glam(),
            Some(Value::Vec3(v)) => Vec2::new(v.x, v.y),
            _ => Vec2::ZERO,
        }
    }

    /// The vectors of the list at `path`; none for a field that is no list.
    pub(crate) fn vectors(&self, path: &str) -> Vec<Vec3> {
        let Some(items) = self.0.get(path).and_then(PropertyValue::as_items) else {
            return Vec::new();
        };
        items.iter().map(|item| item.as_vec3().unwrap_or(Vec3::ZERO)).collect()
    }

    /// The 2D vectors of the list at `path`; none for a field that is no list.
    pub(crate) fn vec2s(&self, path: &str) -> Vec<Vec2> {
        let Some(items) = self.0.get(path).and_then(PropertyValue::as_items) else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|item| match item.as_value() {
                Some(Value::Vec2(v)) => Some(v.to_glam()),
                Some(Value::Vec3(v)) => Some(Vec2::new(v.x, v.y)),
                _ => None,
            })
            .collect()
    }
}
