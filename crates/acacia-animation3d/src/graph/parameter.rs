use std::collections::HashMap;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::descriptor::AnimationParameterKind;

/// Maps parameter names to compact indices for each parameter type.
///
/// Shared across all instances of an animation graph so that
/// [`AnimationParameters`] can store values in flat `Vec`s indexed by `u16`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParameterLayout {
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub(crate) float_names: HashMap<String, u16>,
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub(crate) bool_names: HashMap<String, u16>,
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub(crate) int_names: HashMap<String, u16>,
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub(crate) trigger_names: HashMap<String, u16>,
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub(crate) vec3_names: HashMap<String, u16>,
    pub(crate) float_defaults: Vec<f32>,
    pub(crate) bool_defaults: Vec<bool>,
    pub(crate) int_defaults: Vec<i32>,
    pub(crate) vec3_defaults: Vec<Vec3>,
}

impl acacia_core::Resource for ParameterLayout {}
impl acacia_core::Asset for ParameterLayout {
    const TYPE_NAME: &'static str = "acacia.animation3d.parameterlayout";
}

impl ParameterLayout {
    /// How the graph declares a parameter of this name, if it does.
    pub(crate) fn kind_of(&self, name: &str) -> Option<AnimationParameterKind> {
        if self.float_names.contains_key(name) {
            Some(AnimationParameterKind::Float)
        } else if self.bool_names.contains_key(name) {
            Some(AnimationParameterKind::Bool)
        } else if self.int_names.contains_key(name) {
            Some(AnimationParameterKind::Int)
        } else if self.trigger_names.contains_key(name) {
            Some(AnimationParameterKind::Trigger)
        } else if self.vec3_names.contains_key(name) {
            Some(AnimationParameterKind::Vec3)
        } else {
            None
        }
    }

    pub(crate) fn float_index(&self, name: &str) -> Option<u16> {
        self.float_names.get(name).copied()
    }

    pub(crate) fn bool_index(&self, name: &str) -> Option<u16> {
        self.bool_names.get(name).copied()
    }

    pub(crate) fn int_index(&self, name: &str) -> Option<u16> {
        self.int_names.get(name).copied()
    }

    pub(crate) fn trigger_index(&self, name: &str) -> Option<u16> {
        self.trigger_names.get(name).copied()
    }

    pub(crate) fn vec3_index(&self, name: &str) -> Option<u16> {
        self.vec3_names.get(name).copied()
    }

    pub(crate) fn float_count(&self) -> u16 {
        self.float_names.len() as u16
    }

    pub(crate) fn bool_count(&self) -> u16 {
        self.bool_names.len() as u16
    }

    pub(crate) fn int_count(&self) -> u16 {
        self.int_names.len() as u16
    }

    pub(crate) fn trigger_count(&self) -> u16 {
        self.trigger_names.len() as u16
    }

    pub(crate) fn vec3_count(&self) -> u16 {
        self.vec3_names.len() as u16
    }
}

/// A float parameter of an animation graph, as
/// [`AnimationGraph3D::float`](super::node::AnimationGraph3D::float) names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationFloat {
    name: String,
}

impl AnimationFloat {
    pub(crate) fn named(name: &str) -> Self {
        Self { name: name.to_owned() }
    }

    /// The parameter's name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A bool parameter of an animation graph, as
/// [`AnimationGraph3D::bool`](super::node::AnimationGraph3D::bool) names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationBool {
    name: String,
}

impl AnimationBool {
    pub(crate) fn named(name: &str) -> Self {
        Self { name: name.to_owned() }
    }

    /// The parameter's name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A int parameter of an animation graph, as
/// [`AnimationGraph3D::int`](super::node::AnimationGraph3D::int) names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationInt {
    name: String,
}

impl AnimationInt {
    pub(crate) fn named(name: &str) -> Self {
        Self { name: name.to_owned() }
    }

    /// The parameter's name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A trigger parameter of an animation graph, as
/// [`AnimationGraph3D::trigger`](super::node::AnimationGraph3D::trigger) names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationTrigger {
    name: String,
}

impl AnimationTrigger {
    pub(crate) fn named(name: &str) -> Self {
        Self { name: name.to_owned() }
    }

    /// The parameter's name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A three-component vector parameter of an animation graph, as
/// [`AnimationGraph3D::vector3`](super::node::AnimationGraph3D::vector3) names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationVector3 {
    name: String,
}

impl AnimationVector3 {
    pub(crate) fn named(name: &str) -> Self {
        Self { name: name.to_owned() }
    }

    /// The parameter's name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Runtime storage for animation graph parameters.
///
/// Values are stored in flat `Vec`s indexed by the compact `u16` indices
/// assigned by [`ParameterLayout`]. Graph evaluation uses the fast index-based
/// accessors; game code uses the name-based setters which perform a layout
/// lookup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationParameters {
    pub(crate) floats: Vec<f32>,
    pub(crate) bools: Vec<bool>,
    pub(crate) ints: Vec<i32>,
    pub(crate) triggers: Vec<bool>,
    pub(crate) vec3s: Vec<Vec3>,
    revision: u64,
}

impl AnimationParameters {
    /// Create a new parameter store sized to the given layout, seeded from its
    /// authored defaults with zero-value fallbacks for missing entries.
    pub fn new(layout: &ParameterLayout) -> Self {
        let mut floats = layout.float_defaults.clone();
        floats.resize(layout.float_count() as usize, 0.0);
        let mut bools = layout.bool_defaults.clone();
        bools.resize(layout.bool_count() as usize, false);
        let mut ints = layout.int_defaults.clone();
        ints.resize(layout.int_count() as usize, 0);
        let mut vec3s = layout.vec3_defaults.clone();
        vec3s.resize(layout.vec3_count() as usize, Vec3::ZERO);

        Self {
            floats,
            bools,
            ints,
            triggers: vec![false; layout.trigger_count() as usize],
            vec3s,
            revision: 1,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    // --- Index-based accessors (fast path for graph evaluation) ---------------

    pub fn float(&self, index: u16) -> f32 {
        self.floats[index as usize]
    }

    pub fn bool_val(&self, index: u16) -> bool {
        self.bools[index as usize]
    }

    pub fn int(&self, index: u16) -> i32 {
        self.ints[index as usize]
    }

    pub fn trigger(&self, index: u16) -> bool {
        self.triggers[index as usize]
    }

    pub fn vec3(&self, index: u16) -> Vec3 {
        self.vec3s[index as usize]
    }

    // --- Name-based setters (game code convenience) --------------------------

    /// Set a float parameter by name. Returns `true` if the name was found.
    pub fn set_float(&mut self, layout: &ParameterLayout, name: &str, value: f32) -> bool {
        if let Some(idx) = layout.float_index(name) {
            let slot = &mut self.floats[idx as usize];
            if slot.to_bits() != value.to_bits() {
                *slot = value;
                advance_revision(&mut self.revision);
            }
            true
        } else {
            false
        }
    }

    /// Set a bool parameter by name. Returns `true` if the name was found.
    pub fn set_bool(&mut self, layout: &ParameterLayout, name: &str, value: bool) -> bool {
        if let Some(idx) = layout.bool_index(name) {
            let slot = &mut self.bools[idx as usize];
            if *slot != value {
                *slot = value;
                advance_revision(&mut self.revision);
            }
            true
        } else {
            false
        }
    }

    /// Set an int parameter by name. Returns `true` if the name was found.
    pub fn set_int(&mut self, layout: &ParameterLayout, name: &str, value: i32) -> bool {
        if let Some(idx) = layout.int_index(name) {
            let slot = &mut self.ints[idx as usize];
            if *slot != value {
                *slot = value;
                advance_revision(&mut self.revision);
            }
            true
        } else {
            false
        }
    }

    /// Set a trigger parameter to `true` by name. Returns `true` if the name
    /// was found.
    pub fn set_trigger(&mut self, layout: &ParameterLayout, name: &str) -> bool {
        if let Some(idx) = layout.trigger_index(name) {
            let slot = &mut self.triggers[idx as usize];
            if !*slot {
                *slot = true;
                advance_revision(&mut self.revision);
            }
            true
        } else {
            false
        }
    }

    /// Set a Vec3 parameter by name. Returns `true` if the name was found.
    pub fn set_vec3(&mut self, layout: &ParameterLayout, name: &str, value: Vec3) -> bool {
        if let Some(idx) = layout.vec3_index(name) {
            let slot = &mut self.vec3s[idx as usize];
            if vec3_bits(*slot) != vec3_bits(value) {
                *slot = value;
                advance_revision(&mut self.revision);
            }
            true
        } else {
            false
        }
    }

    /// Reset all trigger parameters to `false`. Called after graph evaluation.
    pub fn reset_triggers(&mut self) {
        self.triggers.fill(false);
    }
}

fn vec3_bits(value: Vec3) -> [u32; 3] {
    let [x, y, z] = value.to_array();
    [x.to_bits(), y.to_bits(), z.to_bits()]
}

fn advance_revision(revision: &mut u64) {
    *revision = revision.wrapping_add(1).max(1);
}

#[cfg(test)]
#[path = "../tests/graph/parameter/mod.rs"]
mod tests;
