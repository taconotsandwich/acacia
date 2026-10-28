pub(crate) mod render3d;

#[test]
fn all_lobe_textures_render_like_the_unpacked_scalar_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::scene::all_lobe_textures_match_scalar_reference(&mut render3d::Fixture::new(&gpu));
}

#[test]
fn blended_glass_reflects_the_ambient_transmissive_glass_does() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = render3d::Fixture::new(&gpu);
    render3d::shading::blended_glass_reflects_the_ambient_transmissive_glass_does(&mut fixture);
}

#[test]
fn deferred_and_forward_pbr_light_a_surface_alike() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = render3d::Fixture::new(&gpu);
    render3d::shading::deferred_and_forward_pbr_light_a_surface_alike(&mut fixture);
}

#[test]
fn deferred_and_forward_pbr_shade_the_lights_their_cluster_lists() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = render3d::Fixture::new(&gpu);
    render3d::shading::deferred_and_forward_pbr_shade_the_lights_their_cluster_lists(&mut fixture);
}

#[test]
fn wgpu_device_renders_geometry() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::qualify(&gpu);
}

#[test]
fn native_device_renders_compact_geometry_bindings() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::qualify(&gpu);
}

#[test]
fn wgpu_device_draws_water() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::water::qualify(&gpu);
}

#[test]
fn native_device_draws_water() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::water::qualify(&gpu);
}

#[test]
fn wgpu_device_draws_the_physical_sky() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::physical::qualify(&gpu);
}

#[test]
fn native_device_draws_the_physical_sky() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::physical::qualify(&gpu);
}

#[test]
fn atmosphere_lights_are_tinted_at_each_view() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::transmittance::qualify(&gpu);
}

#[test]
fn portable_atmosphere_lights_are_tinted_at_each_view() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::transmittance::qualify(&gpu);
}

#[test]
fn full_frame_fog_lights_both_rendering_paths() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::fog::qualify(&gpu);
}

#[test]
fn portable_full_frame_fog_lights_both_rendering_paths() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::fog::qualify(&gpu);
}

#[test]
fn aerial_perspective_follows_opaque_depth() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::aerial::qualify(&gpu, false);
}

#[test]
fn portable_aerial_perspective_follows_opaque_depth() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::aerial::qualify(&gpu, false);
}

#[test]
fn fog_reaches_sky_and_standalone_renderers() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::fog::qualify_sky(&gpu, false);
}

#[test]
fn portable_fog_reaches_sky_and_standalone_renderers() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::fog::qualify_sky(&gpu, false);
}

#[test]
fn transparent_surfaces_receive_media_at_vertex_depth() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::aerial::qualify(&gpu, true);
    render3d::sky::fog::qualify_sky(&gpu, true);
}

#[test]
fn portable_transparent_surfaces_receive_media_at_vertex_depth() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::aerial::qualify(&gpu, true);
    render3d::sky::fog::qualify_sky(&gpu, true);
}

#[test]
fn transmissive_surfaces_receive_media_at_vertex_depth() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::aerial::qualify_glass(&gpu);
    render3d::sky::fog::qualify_glass(&gpu);
}

#[test]
fn portable_transmissive_surfaces_receive_media_at_vertex_depth() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::aerial::qualify_glass(&gpu);
    render3d::sky::fog::qualify_glass(&gpu);
}

#[test]
fn atmosphere_zones_reach_each_rendering_path() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::transmittance::qualify_zones(&gpu);
}

#[test]
fn portable_atmosphere_zones_reach_each_rendering_path() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::transmittance::qualify_zones(&gpu);
}

#[test]
fn clouds_cover_the_sky_without_covering_foreground() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::clouds::qualify(&gpu);
}

#[test]
fn portable_clouds_cover_the_sky_without_covering_foreground() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::clouds::qualify(&gpu);
}

#[test]
fn deferred_split_keeps_diffuse_apart_from_specular_and_emission() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::deferred::split_diffuse_preserves_specular_and_emission(&mut render3d::Fixture::new(
        &gpu,
    ));
}

#[test]
fn portable_deferred_split_keeps_diffuse_apart_from_specular_and_emission() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::deferred::split_diffuse_preserves_specular_and_emission(&mut render3d::Fixture::new(
        &gpu,
    ));
}

#[test]
fn subsurface_profiles_spread_incident_light() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface::diffusion_spreads_incident_light(&gpu);
}

#[test]
fn portable_subsurface_profiles_spread_incident_light() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface::diffusion_spreads_incident_light(&gpu);
}

#[test]
fn subsurface_controls_survive_r16float_storage() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_storage::qualify(&gpu);
}

#[test]
fn portable_subsurface_controls_survive_r16float_storage() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_storage::qualify(&gpu);
}

#[test]
fn subsurface_resolve_keeps_native_rgb_and_msaa_samples() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_resolve::qualify(&gpu);
}

#[test]
fn portable_subsurface_resolve_keeps_native_rgb_and_msaa_samples() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_resolve::qualify(&gpu);
}

#[test]
fn packed_carrier_resolve_preserves_exact_metadata_and_normal_magnitudes() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::packed_carrier::qualify(&gpu);
}

#[test]
fn subsurface_fixture_shaders_validate() {
    for set in render3d::sky::subsurface_storage::SHADERS
        .iter()
        .chain(render3d::sky::subsurface_resolve::SHADERS)
        .chain(render3d::sky::packed_carrier::SHADERS)
        .chain(render3d::sky::subsurface_mixed::SHADERS)
        .chain(render3d::sky::subsurface_physical::SHADERS)
    {
        acacia_shader::validate_variant_set(set).unwrap();
    }
}

#[test]
fn subsurface_output_preserves_ordinary_msaa_slabs() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_mixed::qualify(&gpu);
}

#[test]
fn portable_subsurface_output_preserves_ordinary_msaa_slabs() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_mixed::qualify(&gpu);
}

#[test]
fn subsurface_physical_diffusion_preserves_edges_and_radius() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::qualify(&gpu);
}

#[test]
fn portable_subsurface_physical_diffusion_preserves_edges_and_radius() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::qualify(&gpu);
}

#[test]
fn subsurface_finite_field_preserves_energy_and_profile() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::quality::qualify(&gpu);
}

#[test]
fn portable_subsurface_finite_field_preserves_energy_and_profile() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::quality::qualify(&gpu);
}

#[test]
fn subsurface_gradients_preserve_masks_and_iris() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::matrix::gradients(&gpu);
}

#[test]
fn portable_subsurface_gradients_preserve_masks_and_iris() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::matrix::gradients(&gpu);
}

#[test]
fn subsurface_outputs_preserve_viewports_and_dont_clear() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::matrix::outputs(&gpu);
}

#[test]
fn portable_subsurface_outputs_preserve_viewports_and_dont_clear() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::matrix::outputs(&gpu);
}

#[test]
fn subsurface_captures_preserve_raw_diffusion_and_history() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::matrix::captures(&gpu);
}

#[test]
fn portable_subsurface_captures_preserve_raw_diffusion_and_history() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::matrix::captures(&gpu);
}

#[test]
fn subsurface_transmits_backside_directional_light() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::backside(&gpu);
}

#[test]
fn subsurface_transmission_preserves_physical_controls() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::profiles(&gpu);
}

#[test]
fn portable_subsurface_transmission_preserves_physical_controls() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::profiles(&gpu);
}

#[test]
fn subsurface_transmission_uses_shared_lights() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::lights(&gpu);
}

#[test]
fn portable_subsurface_transmission_uses_shared_lights() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::lights(&gpu);
}

#[test]
fn subsurface_transmission_preserves_ordinary_forward_outputs() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::ordinary_forward(&gpu);
}

#[test]
fn portable_subsurface_transmission_preserves_ordinary_forward_outputs() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::ordinary_forward(&gpu);
}

#[test]
fn subsurface_transmission_obeys_backside_shadows() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::shadows(&gpu);
}

#[test]
fn subsurface_transmission_obeys_contact_mask() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::contacts(&gpu);
}

#[test]
fn portable_subsurface_transmission_obeys_contact_mask() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::subsurface_physical::transmission::contacts(&gpu);
}

#[test]
fn gpu_skinning_keeps_canonical_lightmap_uvs() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::vertex_uv::qualify(&gpu);
}

#[test]
fn reduced_clouds_reach_surfaces_in_each_rendering_path() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::clouds::qualify_depth(&gpu);
}

#[test]
fn portable_reduced_clouds_reach_surfaces_in_each_rendering_path() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::clouds::qualify_depth(&gpu);
}
