use std::collections::HashMap;

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Maps parameter names to compact indices for each parameter type.
///
/// Shared across all instances of an animation graph so that
/// [`AnimationParameters`] can store values in flat `Vec`s indexed by `u16`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParameterLayout {
    pub float_names: HashMap<String, u16>,
    pub bool_names: HashMap<String, u16>,
    pub int_names: HashMap<String, u16>,
    pub trigger_names: HashMap<String, u16>,
    pub vec3_names: HashMap<String, u16>,
    pub float_defaults: Vec<f32>,
    pub bool_defaults: Vec<bool>,
    pub int_defaults: Vec<i32>,
    pub vec3_defaults: Vec<Vec3>,
}

impl acacia_core::Resource for ParameterLayout {}
impl acacia_core::Asset for ParameterLayout {
    const TYPE_NAME: &'static str = "acacia.animation3d.parameterlayout";
}

impl ParameterLayout {
    pub fn float_index(&self, name: &str) -> Option<u16> {
        self.float_names.get(name).copied()
    }

    pub fn bool_index(&self, name: &str) -> Option<u16> {
        self.bool_names.get(name).copied()
    }

    pub fn int_index(&self, name: &str) -> Option<u16> {
        self.int_names.get(name).copied()
    }

    pub fn trigger_index(&self, name: &str) -> Option<u16> {
        self.trigger_names.get(name).copied()
    }

    pub fn vec3_index(&self, name: &str) -> Option<u16> {
        self.vec3_names.get(name).copied()
    }

    pub fn float_count(&self) -> u16 {
        self.float_names.len() as u16
    }

    pub fn bool_count(&self) -> u16 {
        self.bool_names.len() as u16
    }

    pub fn int_count(&self) -> u16 {
        self.int_names.len() as u16
    }

    pub fn trigger_count(&self) -> u16 {
        self.trigger_names.len() as u16
    }

    pub fn vec3_count(&self) -> u16 {
        self.vec3_names.len() as u16
    }
}

/// Runtime storage for animation graph parameters.
///
/// Values are stored in flat `Vec`s indexed by the compact `u16` indices
/// assigned by [`ParameterLayout`]. Graph evaluation uses the fast index-based
/// accessors; game code uses the name-based setters which perform a layout
/// lookup.
#[derive(Debug, Clone)]
pub struct AnimationParameters {
    pub floats: Vec<f32>,
    pub bools: Vec<bool>,
    pub ints: Vec<i32>,
    pub triggers: Vec<bool>,
    pub vec3s: Vec<Vec3>,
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
        }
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
            self.floats[idx as usize] = value;
            true
        } else {
            false
        }
    }

    /// Set a bool parameter by name. Returns `true` if the name was found.
    pub fn set_bool(&mut self, layout: &ParameterLayout, name: &str, value: bool) -> bool {
        if let Some(idx) = layout.bool_index(name) {
            self.bools[idx as usize] = value;
            true
        } else {
            false
        }
    }

    /// Set an int parameter by name. Returns `true` if the name was found.
    pub fn set_int(&mut self, layout: &ParameterLayout, name: &str, value: i32) -> bool {
        if let Some(idx) = layout.int_index(name) {
            self.ints[idx as usize] = value;
            true
        } else {
            false
        }
    }

    /// Set a trigger parameter to `true` by name. Returns `true` if the name
    /// was found.
    pub fn set_trigger(&mut self, layout: &ParameterLayout, name: &str) -> bool {
        if let Some(idx) = layout.trigger_index(name) {
            self.triggers[idx as usize] = true;
            true
        } else {
            false
        }
    }

    /// Set a Vec3 parameter by name. Returns `true` if the name was found.
    pub fn set_vec3(&mut self, layout: &ParameterLayout, name: &str, value: Vec3) -> bool {
        if let Some(idx) = layout.vec3_index(name) {
            self.vec3s[idx as usize] = value;
            true
        } else {
            false
        }
    }

    /// Reset all trigger parameters to `false`. Called after graph evaluation.
    pub fn reset_triggers(&mut self) {
        for t in &mut self.triggers {
            *t = false;
        }
    }
}

#[cfg(test)]
#[path = "../tests/graph/parameter/mod.rs"]
mod tests;
