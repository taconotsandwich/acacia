//! An emissive PBR material glowing the same on the forward paths as on the
//! deferred one.

use acacia_gpu::GpuDevice;
use acacia_material::{AlphaMode, PbrMaterial, MATERIAL_FLAG_TRANSMISSION};

use super::{glowing_blue, world_space_pixels, Pixel, NO_EXTRA};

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
