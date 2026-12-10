pub(crate) mod fixture;
pub(super) mod vertex_uv;

use std::sync::Arc;

use acacia_gpu::{GpuDevice, TextureStore, api};
use acacia_material::{LightingSources, LightingVariant};
use acacia_render::RenderTargetSettings;
use fixture::Fixture;

mod clusters;
pub(super) mod culling;
pub(super) mod deferred;
mod frame;
mod geometry;
mod line_ribbons;
pub(super) mod scene;
pub(super) mod shading;
pub(crate) mod sky_fixture;
mod sky_rays;
#[cfg(feature = "acacia-water")]
mod water;

pub fn qualify(gpu: &GpuDevice) {
    let mut fixture = Fixture::new(gpu);
    frame::camera_clear_reaches_the_frame_target(&fixture);
    geometry::growth_rebinds_draws_and_retains_encoded_resources(&mut fixture);
    geometry::lod_crossfade_dithers_complementary_pixels(&mut fixture);
    scene::clustered_lit_and_transmission_use_the_scene_group(&mut fixture);
    deferred::optional_lighting_groups_render(&fixture);
    sky_fixture::cubemap_sky_turns_with_its_rotation(&fixture);
    sky_fixture::sky_is_drawn_in_pre_exposed_luminance(&fixture);
    sky_rays::cubemap_sky_follows_each_pixel_ray(&fixture);
    culling::culled_instances_draw_through_the_compact_group(fixture);
}
