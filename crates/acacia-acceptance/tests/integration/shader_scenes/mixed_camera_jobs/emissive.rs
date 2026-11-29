//! An emissive PBR material glowing in nits under the camera's exposure, the
//! same on the forward paths as on the deferred one.

use acacia_gpu::GpuDevice;
use acacia_material::{AlphaMode, MATERIAL_FLAG_TRANSMISSION, PbrMaterial};
use acacia_render3d::Camera3D;

use super::{NO_EXTRA, Pixel, world_space_pixels};

/// The black PBR the deferred path draws the box of
/// [`world_space_app`](super::world_space_app) in, glowing blue as bright as
/// the default exposure maps to white.
pub(super) fn glowing_blue() -> PbrMaterial {
    PbrMaterial {
        base_color: [0.0, 0.0, 0.0, 1.0],
        emissive_color: [0.0, 0.0, 1.0],
        emissive_strength: 1.0 / default_pre_exposure(),
        ..Default::default()
    }
}

/// The factor the default camera's Fixed exposure scales scene light by.
pub(super) fn default_pre_exposure() -> f32 {
    let exposure = Camera3D::default().exposure;
    exposure.exposure_multiplier_at(exposure.ev100)
}

/// Check that the [`world_space_pixels`] with the box drawn in `forward` are
/// the ones the deferred path draws it in when it is [`glowing_blue`].
fn check_same_as_deferred(gpu: &GpuDevice, forward: &PbrMaterial) {
    // The box alone, without the sprite behind it.
    let disabled = ["acacia::world_sprites"];
    let deferred = world_space_pixels(gpu, 1, &glowing_blue(), &disabled, NO_EXTRA);
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish];
    assert!(
        want.iter()
            .zip(deferred)
            .all(|(want, got)| want.matches(got)),
        "got {deferred:?} deferred, want {want:?}"
    );
    assert_eq!(
        world_space_pixels(gpu, 1, forward, &disabled, NO_EXTRA),
        deferred
    );
}

#[test]
fn a_blended_emissive_pbr_material_glows_as_it_does_deferred() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Blending at full opacity sends the box down the forward path and draws
    // it as it would be drawn opaque.
    let blended = PbrMaterial {
        alpha_mode: AlphaMode::Blend,
        ..glowing_blue()
    };
    check_same_as_deferred(&gpu, &blended);
}

#[test]
fn a_transmissive_emissive_pbr_material_glows_as_it_does_deferred() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Transmission sends the box down the forward transmissive path, and its
    // black base lets nothing of the scene through.
    let transmissive = PbrMaterial {
        transmission: 1.0,
        lobe_flags: MATERIAL_FLAG_TRANSMISSION,
        ..glowing_blue()
    };
    check_same_as_deferred(&gpu, &transmissive);
}

#[test]
fn emissive_luminance_is_exposed_by_the_camera() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let disabled = ["acacia::world_sprites"];
    // One nit is far below what the default daylight exposure lifts to the
    // display, so it stays dark.
    let one_nit = PbrMaterial {
        emissive_strength: 1.0,
        ..glowing_blue()
    };
    let [_, dim, _] = world_space_pixels(&gpu, 1, &one_nit, &disabled, NO_EXTRA);
    assert!(
        dim[..3].iter().all(|&channel| channel <= 8),
        "got {dim:?}, want one nit dark under the default exposure"
    );
    let [_, lit, _] = world_space_pixels(&gpu, 1, &glowing_blue(), &disabled, NO_EXTRA);
    assert!(Pixel::Bluish.matches(lit), "got {lit:?}, want bluish");
}
