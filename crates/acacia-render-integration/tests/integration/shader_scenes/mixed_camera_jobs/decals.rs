//! A deferred decal changing only the channels it draws of the surface it
//! lands on.

use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Vector3};
use std::f32::consts::FRAC_PI_2;

use acacia_app::App;
use acacia_gpu::GpuDevice;
use acacia_image::ImageFormat;
use acacia_material::{AdvancedRenderingConfig, AdvancedRenderingPlugin, MaterialStore, PbrMaterial};
use acacia_render::AcaciaRenderer;
use acacia_render3d::{Camera3D, Decal, DecalChannels, ExposureSettings, MaterialId};
use glam::Quat;

use super::{Extra, fill_green, loaded, pixel, render, world_space_app};

/// Deferred decals, and the depth copy they project from.
const DECALS: Extra = Extra {
    registries: &[],
    setup: add_decals,
};

fn add_decals(app: &mut App) {
    app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
        decals: true,
        ..Default::default()
    }));
}

const RED: acacia_core::Color = acacia_core::Color::new(1.0, 0.0, 0.0, 1.0);

/// A PBR material of `base_color` whose occlusion texture holds `occlusion`.
fn occluded(base_color: acacia_core::Color, occlusion: u8) -> PbrMaterial {
    PbrMaterial::default()
        .with_base_color(base_color)
        .with_metallic_roughness_texture(Some(loaded(acacia_image::engine::texture_new(
            1,
            1,
            ImageFormat::Rgba8,
            vec![occlusion, 255, 255, 255],
            Vec::new(),
        ))))
}

/// The pixel on the box of [`world_space_app`], drawn deferred in
/// `box_material` under a uniform sky and a red decal projected along the
/// box's front face normal when `decal` is set. The camera's exposure brings
/// the sky irradiance, which the surface's occlusion scales, into view.
fn box_pixel(gpu: &GpuDevice, box_material: PbrMaterial, decal: bool) -> [u8; 4] {
    box_pixel_authored(gpu, box_material, decal, |_| {})
}

/// The [`box_pixel`] of a red decal on a white box, drawn after `author`
/// authors the app's renderer.
pub(super) fn decal_pixel(gpu: &GpuDevice, author: fn(&mut App)) -> [u8; 4] {
    box_pixel_authored(gpu, occluded(acacia_core::Color::WHITE, 255), true, author)
}

/// [`box_pixel`], drawn after `author` authors the app's renderer.
fn box_pixel_authored(gpu: &GpuDevice, box_material: PbrMaterial, decal: bool, author: fn(&mut App)) -> [u8; 4] {
    let (mut app, target, camera3d, _) = world_space_app(gpu, 1, box_material, DECALS);
    app.world.insert_resource(crate::uniform_sky::uniform_sky(gpu, 0.03));
    app.world
        .resource_mut::<AcaciaRenderer>()
        .set_feature_enabled("acacia::world_sprites", false);
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .set_exposure(
            ExposureSettings::default()
                .with_mode(Some(acacia_render::camera::ExposureMode::Fixed))
                .with_ev100(-5.0)
                .with_compensation(0.0),
        )
        .unwrap();
    if decal {
        let material = MaterialId(AssetId::new());
        app.world
            .resource_mut::<MaterialStore>()
            .insert(material, PbrMaterial::default().with_base_color(RED));
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            Decal::default()
                .with_material(material.0.into())
                .with_priority(0)
                .with_layer_mask(acacia_app::RenderLayerMask::ALL)
                .with_channels(DecalChannels::ALL),
        );
        // Turning the decal's projection axis, its local y, onto the world z
        // of the box's front face at z = 10.5 keeps the face's normal. The
        // decal reaches far along that axis, since the G-buffer holds the
        // depth it projects from at half precision, which at this distance
        // puts the face several units off.
        app.world.add_component(
            entity,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::new(-16.0, 0.0, 10.5))
                .with_local_rotation(Quat::from_rotation_x(FRAC_PI_2).to_script())
                .with_local_scale(Vector3::new(24.0, 100.0, 24.0))
                .to_world(),
        );
    }
    author(&mut app);
    fill_green(&app, &target, gpu);
    pixel(&render(&mut app, &target, gpu), 24)
}

#[test]
fn a_decal_keeps_the_occlusion_of_the_surface_it_draws_on() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let half_occluded_red = box_pixel(&gpu, occluded(RED, 128), false);
    let unoccluded_red = box_pixel(&gpu, occluded(RED, 255), false);
    assert_ne!(
        half_occluded_red, unoccluded_red,
        "occlusion must show at this exposure"
    );
    // The decal draws its albedo over a white box, and leaves the box's
    // occlusion as the box wrote it.
    assert_eq!(
        box_pixel(&gpu, occluded(acacia_core::Color::WHITE, 128), true),
        half_occluded_red
    );
}
