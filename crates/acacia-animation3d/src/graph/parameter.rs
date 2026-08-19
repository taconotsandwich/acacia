use std::collections::HashMap;

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Maps parameter names to compact indices for each parameter type.
///
/// Shared across all instances of an animation graph so that
/// [`AnimationParameters`] can store values in flat `Vec`s indexed by `u16`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParameterLayout {
    pub float_names: HashMap<String, u16>,
    pub bool_names: HashMap<String, u16>,
    pub int_names: HashMap<String, u16>,
    pub trigger_names: HashMap<String, u16>,
    pub vec3_names: HashMap<String, u16>,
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
    /// Create a new parameter store sized to the given layout, with all values
    /// set to their defaults (`0.0`, `false`, `0`, `false`, `Vec3::ZERO`).
    pub fn new(layout: &ParameterLayout) -> Self {
        Self {
            floats: vec![0.0; layout.float_count() as usize],
            bools: vec![false; layout.bool_count() as usize],
            ints: vec![0; layout.int_count() as usize],
            triggers: vec![false; layout.trigger_count() as usize],
            vec3s: vec![Vec3::ZERO; layout.vec3_count() as usize],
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
mod tests {
    use super::*;

    fn sample_layout() -> ParameterLayout {
        let mut layout = ParameterLayout::default();
        layout.float_names.insert("speed".into(), 0);
        layout.float_names.insert("blend".into(), 1);
        layout.bool_names.insert("grounded".into(), 0);
        layout.int_names.insert("combo".into(), 0);
        layout.trigger_names.insert("jump".into(), 0);
        layout.trigger_names.insert("attack".into(), 1);
        layout.vec3_names.insert("aim_dir".into(), 0);
        layout
    }

    #[test]
    fn test_parameter_layout_indices() {
        let layout = sample_layout();

        assert_eq!(layout.float_index("speed"), Some(0));
        assert_eq!(layout.float_index("blend"), Some(1));
        assert_eq!(layout.float_index("missing"), None);

        assert_eq!(layout.bool_index("grounded"), Some(0));
        assert_eq!(layout.int_index("combo"), Some(0));
        assert_eq!(layout.trigger_index("jump"), Some(0));
        assert_eq!(layout.trigger_index("attack"), Some(1));
        assert_eq!(layout.vec3_index("aim_dir"), Some(0));

        assert_eq!(layout.float_count(), 2);
        assert_eq!(layout.bool_count(), 1);
        assert_eq!(layout.int_count(), 1);
        assert_eq!(layout.trigger_count(), 2);
        assert_eq!(layout.vec3_count(), 1);
    }

    #[test]
    fn test_animation_parameters_defaults() {
        let layout = sample_layout();
        let params = AnimationParameters::new(&layout);

        assert_eq!(params.floats.len(), 2);
        assert_eq!(params.bools.len(), 1);
        assert_eq!(params.ints.len(), 1);
        assert_eq!(params.triggers.len(), 2);
        assert_eq!(params.vec3s.len(), 1);

        assert_eq!(params.float(0), 0.0);
        assert_eq!(params.float(1), 0.0);
        assert!(!params.bool_val(0));
        assert_eq!(params.int(0), 0);
        assert!(!params.trigger(0));
        assert!(!params.trigger(1));
        assert_eq!(params.vec3(0), Vec3::ZERO);
    }

    #[test]
    fn test_set_get_float() {
        let layout = sample_layout();
        let mut params = AnimationParameters::new(&layout);

        assert!(params.set_float(&layout, "speed", 3.5));
        assert_eq!(params.float(0), 3.5);

        assert!(params.set_float(&layout, "blend", 0.75));
        assert_eq!(params.float(1), 0.75);
    }

    #[test]
    fn test_set_get_bool() {
        let layout = sample_layout();
        let mut params = AnimationParameters::new(&layout);

        assert!(params.set_bool(&layout, "grounded", true));
        assert!(params.bool_val(0));

        assert!(params.set_bool(&layout, "grounded", false));
        assert!(!params.bool_val(0));
    }

    #[test]
    fn test_trigger_auto_reset() {
        let layout = sample_layout();
        let mut params = AnimationParameters::new(&layout);

        assert!(params.set_trigger(&layout, "jump"));
        assert!(params.trigger(0));
        assert!(!params.trigger(1));

        params.reset_triggers();
        assert!(!params.trigger(0));
        assert!(!params.trigger(1));
    }

    #[test]
    fn test_set_unknown_name_returns_false() {
        let layout = sample_layout();
        let mut params = AnimationParameters::new(&layout);

        assert!(!params.set_float(&layout, "nonexistent", 1.0));
        assert!(!params.set_bool(&layout, "nonexistent", true));
        assert!(!params.set_int(&layout, "nonexistent", 42));
        assert!(!params.set_trigger(&layout, "nonexistent"));
        assert!(!params.set_vec3(&layout, "nonexistent", Vec3::ONE));
    }
}
