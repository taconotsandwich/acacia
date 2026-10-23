//! The one extension lobe or the shading model the G-buffer holds,
//! lighting a surface on a deferred renderer as a forward renderer lights
//! it.

use acacia_app::App;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::PointLight3D;
use acacia_material::{Anisotropy, Clearcoat, Hair, PbrMaterial, ShadingModel, ShadingPath, Sheen};
use glam::Vec3;

use super::super::NO_EXTRA;
use super::{face_pixel, glossy_black, lamp, sun, FACE, FORWARD};

/// Check that the lobe or shading model of `material`, which brightens or
/// darkens the green of the middle of the face lit by `lights` by 16 levels
/// or more over `plain`, routes to the G-buffer and lights the face there as
/// it does on a forward renderer.
fn check_deferred_as_forward(
    gpu: &GpuDevice,
    plain: PbrMaterial,
    material: PbrMaterial,
    lights: fn(&mut App),
) {
    for sample_count in [1, 4] {
        let without = face_pixel(gpu, sample_count, FORWARD, plain.clone(), lights);
        let forward = face_pixel(gpu, sample_count, FORWARD, material.clone(), lights);
        assert!(
            forward[1].abs_diff(without[1]) >= 16,
            "at {sample_count}x the lobe shows {forward:?} forward, without it {without:?}"
        );
        let deferred = face_pixel(gpu, sample_count, NO_EXTRA, material.clone(), lights);
        assert!(
            deferred
                .iter()
                .zip(forward)
                .all(|(d, f)| d.abs_diff(f) <= 8),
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
        PointLight3D {
            intensity: lumens,
            range: 60.0,
            casts_shadows: false,
            ..Default::default()
        },
    );
    app.world.add_component(
        lamp,
        GlobalTransform3D {
            position: FACE + offset,
            ..Default::default()
        },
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
    let standard = PbrMaterial {
        base_color: [0.6, 0.4, 0.2, 1.0],
        roughness: 0.4,
        ..Default::default()
    };
    let mut hair = PbrMaterial {
        shading_model: ShadingModel::Hair,
        ..standard.clone()
    };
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
