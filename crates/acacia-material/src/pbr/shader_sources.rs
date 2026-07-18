use super::*;

impl PbrMaterial {
    pub fn gbuffer_shader_source() -> String {
        Self::gbuffer_shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the gbuffer geometry shader with fixed material bindings.
    pub fn gbuffer_shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        let mut provider = InMemorySourceProvider::new();
        provider.insert(
            "shaders/common/constants.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl")),
        );
        provider.insert(
            "shaders/common/math.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/math.wgsl")),
        );
        provider.insert(
            "shaders/common/uniforms.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/uniforms.wgsl")),
        );
        provider.insert(
            "shaders/common/vertex.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/vertex.wgsl")),
        );
        provider.insert(
            "shaders/common/instance.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/instance.wgsl")),
        );
        provider.insert(
            "shaders/common/noise.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/noise.wgsl")),
        );
        provider.insert(
            "shaders/common/lod_dither.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/lod_dither.wgsl")),
        );
        provider.insert(
            "shaders/pbr/brdf.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/brdf.wgsl")),
        );
        provider.insert(
            "shaders/pbr/gbuffer_material.wgsl",
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/pbr/gbuffer_material.wgsl"
            )),
        );
        provider.insert(
            "shaders/pbr/gbuffer_lighting.wgsl",
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/pbr/gbuffer_lighting.wgsl"
            )),
        );
        provider.insert(
            "shaders/light/types.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/light/types.wgsl")),
        );
        let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/gbuffer.wgsl"));
        let output = preprocess("shaders/pbr/gbuffer.wgsl", root_source, defines, &provider)
            .expect("gbuffer shader preprocessing failed");
        output.wgsl
    }

    /// Preprocess the deferred lighting shader from `shaders/pbr/lighting.wgsl`.
    pub fn lighting_shader_source() -> String {
        Self::lighting_shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the deferred lighting shader with custom defines
    /// (e.g. `HAS_SHADOWS` when shadow data is available).
    pub fn lighting_shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        let mut provider = InMemorySourceProvider::new();
        provider.insert(
            "shaders/common/constants.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl")),
        );
        provider.insert(
            "shaders/common/math.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/math.wgsl")),
        );
        provider.insert(
            "shaders/pbr/brdf.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/brdf.wgsl")),
        );
        provider.insert(
            "shaders/fullscreen.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/fullscreen.wgsl")),
        );
        let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/lighting.wgsl"));
        let output = preprocess("shaders/pbr/lighting.wgsl", root_source, defines, &provider)
            .expect("lighting shader preprocessing failed");
        output.wgsl
    }
}
