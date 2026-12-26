use acacia_shader_groups::ShaderRegistry;

pub(super) fn register(registry: &mut ShaderRegistry) {
    #[cfg(feature = "acacia-rendering")]
    {
        acacia_rendering_shader_aot::register(registry);
        acacia_vfx_shader_aot::register(registry);
    }
    #[cfg(feature = "acacia-rendering2d")]
    acacia_rendering2d_shader_aot::register(registry);
    #[cfg(feature = "acacia-animation2d")]
    acacia_animation2d_shader_aot::register(registry);
    #[cfg(feature = "acacia-lighting2d")]
    acacia_light2d_shader_aot::register(registry);
    #[cfg(feature = "acacia-tilemap")]
    acacia_tilemap2d_shader_aot::register(registry);
    #[cfg(feature = "acacia-post")]
    acacia_post_shader_aot::register(registry);
    #[cfg(feature = "acacia-rendering3d")]
    acacia_rendering3d_shader_aot::register(registry);
    #[cfg(feature = "acacia-ui")]
    acacia_ui_shader_aot::register(registry);
    #[cfg(feature = "acacia-environment3d")]
    acacia_environment_shader_aot::register(registry);
    #[cfg(feature = "acacia-water")]
    acacia_water_shader_aot::register(registry);
    #[cfg(feature = "acacia-terrain2d")]
    acacia_terrain2d_shader_aot::register(registry);
    #[cfg(feature = "acacia-terrain3d")]
    acacia_terrain3d_shader_aot::register(registry);
}
