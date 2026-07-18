use super::*;

pub(super) fn ssim_sphere_material(lobe_flags: u32) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.75, 0.3, 0.2, 1.0],
        metallic: 0.1,
        roughness: 0.5,
        lobe_flags,
        ..Default::default()
    }
}

/// SSIM guard: the same lit sphere via deferred vs forced-forward must agree
/// to MSSIM >= 0.98. Differences come only from G-buffer quantization (Rgba8
/// albedo, fp16 normal, fp16-packed NDC depth for position reconstruction),
/// not from shading logic.
#[test]
fn forward_and_deferred_sphere_shading_match() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let deferred = render_spheres(
        gpu,
        &[SphereSpec {
            material: ssim_sphere_material(0),
            position: Vec3::ZERO,
            route: Route::Deferred,
        }],
        true,
    );
    let forward = render_spheres(
        gpu,
        &[SphereSpec {
            material: ssim_sphere_material(MATERIAL_FLAG_SPECULAR),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );

    // Sanity: the sphere is actually rendered in both images (not background).
    let (cx, cy) = project(Vec3::ZERO);
    assert_ne!(
        rgb_at(&deferred, cx, cy),
        [0, 0, 0],
        "deferred sphere must cover the centre pixel"
    );
    assert_ne!(
        rgb_at(&forward, cx, cy),
        [0, 0, 0],
        "forward sphere must cover the centre pixel"
    );

    let deferred_img = rgba_to_rgb_image(&deferred);
    let forward_img = rgba_to_rgb_image(&forward);
    let similarity = image_compare::rgb_similarity_structure(
        &Algorithm::MSSIMSimple,
        &deferred_img,
        &forward_img,
    )
    .expect("MSSIM compare on equal-size images");
    eprintln!(
        "forward_opaque_pbr SSIM(deferred, forward) = {:.6}",
        similarity.score
    );
    assert!(
        similarity.score >= 0.98,
        "deferred vs forced-forward sphere MSSIM {:.6} fell below 0.98",
        similarity.score
    );
}
