//! TweenRegistry: custom-component property bindings (see spec 7f §4.8).

use acacia_core::ComponentTypeId;
use hashbrown::HashMap;

/// Records `(ComponentTypeId, byte_offset) -> debug_name` for custom property
/// bindings registered at plugin startup, alongside typed field metadata.
/// Playback resolves and retains validated accessors during compilation;
/// evaluation reacquires components without retaining raw storage pointers.
#[derive(Default)]
pub struct TweenRegistry {
    pub(crate) fields: HashMap<
        (ComponentTypeId, std::sync::Arc<str>),
        std::sync::Arc<crate::typed_binding::RegisteredField>,
    >,
    float_bindings: HashMap<(ComponentTypeId, u32), &'static str>,
    color_bindings: HashMap<(ComponentTypeId, u32), &'static str>,
}

impl TweenRegistry {
    /// Register an `f32` field for tweening. Last write wins for duplicate
    /// `(type, offset)` pairs.
    pub fn register_float(
        &mut self,
        component_type: ComponentTypeId,
        byte_offset: u32,
        debug_name: &'static str,
    ) {
        debug_assert!(
            byte_offset.is_multiple_of(4),
            "float byte_offset must be 4-byte aligned",
        );
        self.float_bindings
            .insert((component_type, byte_offset), debug_name);
    }

    /// Register a `Vec4` color field for tweening. Last write wins for
    /// duplicate `(type, offset)` pairs.
    pub fn register_color(
        &mut self,
        component_type: ComponentTypeId,
        byte_offset: u32,
        debug_name: &'static str,
    ) {
        debug_assert!(
            byte_offset.is_multiple_of(16),
            "color byte_offset must be 16-byte aligned",
        );
        self.color_bindings
            .insert((component_type, byte_offset), debug_name);
    }

    /// Lookup the debug name for a registered float binding.
    pub fn get_float_name(
        &self,
        component_type: ComponentTypeId,
        byte_offset: u32,
    ) -> Option<&'static str> {
        self.float_bindings
            .get(&(component_type, byte_offset))
            .copied()
    }

    /// Lookup the debug name for a registered color binding.
    pub fn get_color_name(
        &self,
        component_type: ComponentTypeId,
        byte_offset: u32,
    ) -> Option<&'static str> {
        self.color_bindings
            .get(&(component_type, byte_offset))
            .copied()
    }

    /// Iterate all registered float bindings as `(type, offset, debug_name)`.
    pub fn float_bindings(
        &self,
    ) -> impl Iterator<Item = (ComponentTypeId, u32, &'static str)> + '_ {
        self.float_bindings
            .iter()
            .map(|(&(tid, off), &name)| (tid, off, name))
    }

    /// Iterate all registered color bindings as `(type, offset, debug_name)`.
    pub fn color_bindings(
        &self,
    ) -> impl Iterator<Item = (ComponentTypeId, u32, &'static str)> + '_ {
        self.color_bindings
            .iter()
            .map(|(&(tid, off), &name)| (tid, off, name))
    }
}

impl acacia_ecs::Resource for TweenRegistry {}
