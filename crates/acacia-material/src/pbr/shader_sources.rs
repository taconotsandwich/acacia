use std::collections::BTreeSet;

use super::*;

impl PbrMaterial {
    pub fn gbuffer_shader_source() -> String {
        Self::gbuffer_shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the gbuffer geometry shader with fixed material bindings,
    /// composing the [`crate::shader_registry::PBR_GBUFFER`] entry.
    pub fn gbuffer_shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        crate::shader_registry::compose(&crate::shader_registry::PBR_GBUFFER, defines)
    }

    /// Preprocess the deferred lighting shader from `shaders/pbr/lighting.wgsl`.
    pub fn lighting_shader_source() -> String {
        Self::lighting_shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the deferred lighting shader with custom defines
    /// (e.g. `HAS_SHADOWS` when shadow data is available), composing the
    /// [`crate::shader_registry::PBR_DEFERRED_LIGHTING`] entry.
    pub fn lighting_shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        crate::shader_registry::compose(&crate::shader_registry::PBR_DEFERRED_LIGHTING, defines)
    }
}
