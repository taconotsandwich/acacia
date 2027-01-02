//! The one extension lobe or the shading model the G-buffer holds,
//! lighting a surface on a deferred renderer as a forward renderer lights
//! it. An Eye also refracts the view through its cornea onto the iris below
//! it, which its own normal shades.

use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Quaternion, Vector3, Vector4};
use std::f32::consts::PI;

use acacia_app::App;
use acacia_gpu::GpuDevice;
use acacia_image::{ImageFormat, Texture};
use acacia_light3d::{DirectionalLight3D, PointLight3D};
use acacia_material::{Anisotropy, Clearcoat, Eye, Hair, MaterialStore, PbrMaterial, ShadingModel, ShadingPath, Sheen};
use acacia_mesh::primitives::cube_mesh;
use acacia_render3d::{Camera3D, MaterialId, MeshRenderer};
use glam::{Quat, Vec3};

use super::super::NO_EXTRA;
use super::{Extra, FACE, FORWARD, SIZE, face_pixel, glossy_black, lamp, loaded, pixel, render, sun, world_space_app};

/// Check that the lobe or shading model of `material`, which brightens or
/// darkens the green of the middle of the face lit by `lights` by 16 levels
/// or more over `plain`, routes to the G-buffer and lights the face there as
/// it does on a forward renderer.
fn check_deferred_as_forward(gpu: &GpuDevice, plain: PbrMaterial, material: PbrMaterial, lights: fn(&mut App)) {
    for sample_count in [1, 4] {
        let without = face_pixel(gpu, sample_count, FORWARD, plain.clone(), lights);
        let forward = face_pixel(gpu, sample_count, FORWARD, material.clone(), lights);
        assert!(
            forward[1].abs_diff(without[1]) >= 16,
            "at {sample_count}x the lobe shows {forward:?} forward, without it {without:?}"
        );
        let deferred = face_pixel(gpu, sample_count, NO_EXTRA, material.clone(), lights);
        assert!(
            deferred.iter().zip(forward).all(|(d, f)| d.abs_diff(f) <= 8),
            "at {sample_count}x got {deferred:?} deferred, want {forward:?} as forward"
        );
    }
    assert_eq!(material.shading_path(), ShadingPath::Deferred);
}

/// A point light of `lumens` at `offset` from [`FACE`], reaching well past
/// it.
fn lamp_at(app: &mut App, offset: Vec3, lumens: f32) {
    let lamp = app.world.spawn();
    app.world.add_component(
        lamp,
        PointLight3D::default()
            .with_intensity(lumens)
            .unwrap()
            .with_range(60.0)
            .unwrap()
            .with_casts_shadows(false),
    );
    app.world.add_component(
        lamp,
        acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + offset).to_script())
            .to_world(),
    );
}

/// A lamp 20 units over [`FACE`], far enough that the middle pixel, half a
/// pixel off the face's middle, sits on the peak of a tight highlight.
fn overhead_lamp(app: &mut App) {
    lamp_at(app, 20.0 * Vec3::Z, 2000.0);
}

/// A lamp 45 degrees along +x over [`FACE`], whose highlight on the middle
/// pixel lies along x, the tangent of the face, and well off its peak.
fn raking_lamp(app: &mut App) {
    lamp_at(app, Vec3::new(12.0, 0.0, 12.0), 32000.0);
}

/// The coat, smoother than the base, gathers the [`overhead_lamp`] into a
/// brighter highlight.
#[test]
fn a_deferred_renderer_shades_a_clearcoat_as_a_forward_one_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut coated = glossy_black();
    coated.set_clearcoat(Clearcoat {
        factor: 1.0,
        roughness: 0.25,
        ..Default::default()
    });
    check_deferred_as_forward(&gpu, glossy_black(), coated, overhead_lamp);
}

/// The sheen rises toward grazing light, so the [`sun`] 45 degrees off the
/// face shows it on a black surface.
#[test]
fn a_deferred_renderer_shades_a_sheen_as_a_forward_one_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut velvet = glossy_black();
    velvet.set_sheen(Sheen {
        color: [1.0; 3],
        roughness: 1.0,
        ..Default::default()
    });
    check_deferred_as_forward(&gpu, glossy_black(), velvet, sun);
}

/// The highlight stretched along the tangent reaches the middle pixel from
/// the [`raking_lamp`], where the round one has faded.
#[test]
fn a_deferred_renderer_shades_an_anisotropy_as_a_forward_one_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut brushed = glossy_black();
    brushed.set_anisotropy(Anisotropy {
        strength: 0.8,
        ..Default::default()
    });
    check_deferred_as_forward(&gpu, glossy_black(), brushed, raking_lamp);
}

/// Blond strands running across the face, which scatter some light between
/// them, and the same surface shaded as a Standard one.
fn blond_hair() -> (PbrMaterial, PbrMaterial) {
    let standard = PbrMaterial::default()
        .with_base_color(acacia_core::Color::from_linear(Vector4::new(0.6, 0.4, 0.2, 1.0)))
        .with_roughness(0.4);
    let mut hair = standard.clone().with_shading_model(ShadingModel::Hair);
    hair.set_hair(Hair {
        scatter: 0.5,
        ..Default::default()
    });
    (standard, hair)
}

#[test]
fn a_deferred_renderer_shades_hair_under_a_lamp_as_a_forward_one_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (standard, hair) = blond_hair();
    check_deferred_as_forward(&gpu, standard, hair, lamp);
}

/// The [`sun`] runs 45 degrees along the strands, which shifts the lobes.
#[test]
fn a_deferred_renderer_shades_hair_under_the_sun_as_a_forward_one_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (standard, hair) = blond_hair();
    check_deferred_as_forward(&gpu, standard, hair, sun);
}

/// A texture of `width` texels in one row, the texel at `x` of `texel(x)`.
fn row_texture(width: u32, texel: impl Fn(u32) -> [u8; 4]) -> Texture {
    acacia_image::engine::texture_new(
        width,
        1,
        ImageFormat::Rgba8,
        (0..width).flat_map(texel).collect(),
        Vec::new(),
    )
}

/// A rough sheet of `model`, white across the middle 0.45 of its width and
/// black past it, with a cornea of `cornea_ior` over an iris 0.3 of the
/// sheet's width below it.
fn banded(model: ShadingModel, cornea_ior: f32) -> PbrMaterial {
    let band = row_texture(256, |x| {
        let u = (x as f32 + 0.5) / 256.0;
        let level = if (u - 0.5).abs() < 0.225 { 255 } else { 0 };
        [level, level, level, 255]
    });
    let mut material = PbrMaterial::default()
        .with_base_color(acacia_core::Color::WHITE)
        .with_roughness(1.0)
        .with_albedo_texture(Some(loaded(band)))
        .with_shading_model(model);
    material.set_eye(Eye {
        cornea_ior,
        iris_depth: 0.3,
    });
    material
}

/// A sheet of `material` at z = 20, 200 units wide, wider than the Camera3D
/// of the [`world_space_app`] sees, hiding the box and the sprite. The
/// Camera3D sees its middle row 1.6 units to a pixel, up to 30 degrees off
/// its normal at the sides.
fn spawn_sheet(app: &mut App, material: PbrMaterial) {
    let id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(id, material);
    let sheet = app.world.spawn();
    app.world.add_component(
        sheet,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(sheet, MeshRenderer::default().with_material(id.into()));
    app.world.add_component(
        sheet,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 0.0, 20.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::new(200.0, 200.0, 1.0))
            .to_world(),
    );
}

/// A sun of 2 lux shining straight down onto the sheet.
fn overhead_sun(app: &mut App) {
    let sun = app.world.spawn();
    app.world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_intensity(2.0)
            .unwrap()
            .with_casts_shadows(false),
    );
    app.world.add_component(
        sun,
        acacia_ecs::Transform3D::identity()
            .with_local_rotation(Quat::from_rotation_y(PI).to_script())
            .to_world(),
    );
}

/// The green of each pixel of the middle row the Camera3D of the
/// [`world_space_app`] with what `extra` adds draws the sheet of `material`
/// in under the [`overhead_sun`].
fn row_green(gpu: &GpuDevice, extra: Extra, material: PbrMaterial) -> Vec<u8> {
    let (mut app, target, camera3d, _) = world_space_app(gpu, 1, PbrMaterial::default(), extra);
    {
        let mut cam = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
        let mut exposure = cam.exposure();
        exposure.ev100 = 0.0;
        cam.set_exposure(exposure).unwrap();
    }
    spawn_sheet(&mut app, material);
    overhead_sun(&mut app);
    let pixels = render(&mut app, &target, gpu);
    (0..SIZE).map(|x| pixel(&pixels, x)[1]).collect()
}

/// The first and last pixel of the white band of `row`, brighter than half
/// its brightest.
fn band(row: &[u8]) -> (usize, usize) {
    let brightest = *row.iter().max().unwrap();
    assert!(brightest >= 64, "the sun leaves the band dark: {row:?}");
    let lit = |green: &u8| *green > brightest / 2;
    (row.iter().position(lit).unwrap(), row.iter().rposition(lit).unwrap())
}

fn width((first, last): (usize, usize)) -> usize {
    last + 1 - first
}

/// The view enters the cornea and runs on, bent toward its normal, down to
/// the iris, where it lands further out from the middle than it entered.
/// The band, drawn on the iris, so narrows from both sides: by about 18
/// pixels at the cornea's 1.376, by about 4 less through a cornea of air,
/// which bends nothing.
#[test]
fn an_eye_refracts_the_view_through_its_cornea_onto_its_iris() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let surface = band(&row_green(&gpu, FORWARD, banded(ShadingModel::Standard, 1.376)));
    let eye = banded(ShadingModel::Eye, 1.376);
    let forward = row_green(&gpu, FORWARD, eye.clone());
    let refracted = band(&forward);
    let straight = band(&row_green(&gpu, FORWARD, banded(ShadingModel::Eye, 1.0)));
    assert!(
        refracted.0 > surface.0 && refracted.1 < surface.1,
        "the band spans {refracted:?} through the cornea, {surface:?} on the surface"
    );
    assert!(
        width(surface) >= width(refracted) + 8,
        "the band spans {refracted:?} through the cornea, {surface:?} on the surface"
    );
    assert!(
        width(refracted) >= width(straight) + 2,
        "the band spans {refracted:?} through the cornea, {straight:?} through air"
    );
    let deferred = row_green(&gpu, NO_EXTRA, eye.clone());
    assert!(
        deferred.iter().zip(&forward).all(|(d, f)| d.abs_diff(*f) <= 8),
        "got {deferred:?} deferred, want {forward:?} as forward"
    );
    assert_eq!(eye.shading_path(), ShadingPath::Deferred);
}

/// One texel of `rgba`.
fn texel(rgba: [u8; 4]) -> Texture {
    row_texture(1, |_| rgba)
}

/// A rough grey Eye, and the same Eye whose iris normal its coat normal
/// texture tilts 60 degrees along the face's tangent, which halves the
/// light the [`lamp`] in front of the face gives the iris.
fn tilted_iris() -> (PbrMaterial, PbrMaterial) {
    let plain = PbrMaterial::default()
        .with_base_color(acacia_core::Color::new(0.5, 0.5, 0.5, 1.0))
        .with_roughness(1.0)
        .with_shading_model(ShadingModel::Eye);
    let tilted = plain.clone().with_clearcoat(Clearcoat {
        normal_texture_asset: Some(loaded(texel([238, 128, 191, 255]))),
        ..plain.clearcoat()
    });
    (plain, tilted)
}

#[test]
fn a_deferred_renderer_shades_an_iris_normal_as_a_forward_one_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (plain, tilted) = tilted_iris();
    check_deferred_as_forward(&gpu, plain.clone(), tilted.clone(), lamp);
    // Where the coat texture clears the iris mask, the cornea shows no iris
    // and the tilt shades nothing.
    let irisless = tilted.clone().with_clearcoat(Clearcoat {
        texture_asset: Some(loaded(texel([0, 255, 0, 255]))),
        ..tilted.clearcoat()
    });
    for sample_count in [1, 4] {
        for extra in [FORWARD, NO_EXTRA] {
            let want = face_pixel(&gpu, sample_count, extra, plain.clone(), lamp);
            let got = face_pixel(&gpu, sample_count, extra, irisless.clone(), lamp);
            assert!(
                got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 2),
                "at {sample_count}x the tilt past the mask shows {got:?}, without it {want:?}"
            );
        }
    }
}
