use std::collections::HashMap;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::ids::AnimationParameterKind;
use super::parameter_name::AnimationParameterName;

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

/// A float parameter handle of an animation graph.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationFloat {
    name: String,
    interned: AnimationParameterName,
}

impl AnimationFloat {
    pub(crate) fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            interned: AnimationParameterName::new(name),
        }
    }

    pub(crate) fn interned(&self) -> AnimationParameterName {
        self.interned
    }

    /// The parameter's name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A bool parameter handle of an animation graph.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationBool {
    name: String,
    interned: AnimationParameterName,
}

impl AnimationBool {
    pub(crate) fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            interned: AnimationParameterName::new(name),
        }
    }

    pub(crate) fn interned(&self) -> AnimationParameterName {
        self.interned
    }

    /// The parameter's name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// An int parameter handle of an animation graph.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationInt {
    name: String,
    interned: AnimationParameterName,
}

impl AnimationInt {
    pub(crate) fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            interned: AnimationParameterName::new(name),
        }
    }

    pub(crate) fn interned(&self) -> AnimationParameterName {
        self.interned
    }

    /// The parameter's name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A trigger parameter handle of an animation graph.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationTrigger {
    name: String,
    interned: AnimationParameterName,
}

impl AnimationTrigger {
    pub(crate) fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            interned: AnimationParameterName::new(name),
        }
    }

    pub(crate) fn interned(&self) -> AnimationParameterName {
        self.interned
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

    /// Set a float parameter by name. Returns `true` if the name was found.
    pub fn set_float(&mut self, layout: &ParameterLayout, name: &str, value: f32) -> bool {
        layout
            .float_index(name)
            .map(|index| self.set_float_at(index, value))
            .is_some()
    }

    /// Set the float parameter at `index` of its layout.
    pub fn set_float_at(&mut self, index: u16, value: f32) {
        let slot = &mut self.floats[index as usize];
        if slot.to_bits() != value.to_bits() {
            *slot = value;
            advance_revision(&mut self.revision);
        }
    }

    /// Set a bool parameter by name. Returns `true` if the name was found.
    pub fn set_bool(&mut self, layout: &ParameterLayout, name: &str, value: bool) -> bool {
        layout
            .bool_index(name)
            .map(|index| self.set_bool_at(index, value))
            .is_some()
    }

    /// Set the bool parameter at `index` of its layout.
    pub fn set_bool_at(&mut self, index: u16, value: bool) {
        let slot = &mut self.bools[index as usize];
        if *slot != value {
            *slot = value;
            advance_revision(&mut self.revision);
        }
    }

    /// Set an int parameter by name. Returns `true` if the name was found.
    pub fn set_int(&mut self, layout: &ParameterLayout, name: &str, value: i32) -> bool {
        layout
            .int_index(name)
            .map(|index| self.set_int_at(index, value))
            .is_some()
    }

    /// Set the int parameter at `index` of its layout.
    pub fn set_int_at(&mut self, index: u16, value: i32) {
        let slot = &mut self.ints[index as usize];
        if *slot != value {
            *slot = value;
            advance_revision(&mut self.revision);
        }
    }

    /// Set a trigger parameter to `true` by name. Returns `true` if the name
    /// was found.
    pub fn set_trigger(&mut self, layout: &ParameterLayout, name: &str) -> bool {
        layout
            .trigger_index(name)
            .map(|index| self.set_trigger_at(index))
            .is_some()
    }

    /// Set the trigger parameter at `index` of its layout to `true`.
    pub fn set_trigger_at(&mut self, index: u16) {
        let slot = &mut self.triggers[index as usize];
        if !*slot {
            *slot = true;
            advance_revision(&mut self.revision);
        }
    }

    /// Set a Vec3 parameter by name. Returns `true` if the name was found.
    pub fn set_vec3(&mut self, layout: &ParameterLayout, name: &str, value: Vec3) -> bool {
        layout
            .vec3_index(name)
            .map(|index| self.set_vec3_at(index, value))
            .is_some()
    }

    /// Set the Vec3 parameter at `index` of its layout.
    pub fn set_vec3_at(&mut self, index: u16, value: Vec3) {
        let slot = &mut self.vec3s[index as usize];
        if vec3_bits(*slot) != vec3_bits(value) {
            *slot = value;
            advance_revision(&mut self.revision);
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
