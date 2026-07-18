use super::*;

fn emissive_material(emissive: [f32; 3], lobe_flags: u32) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.0, 0.0, 0.0, 1.0],
        metallic: 0.0,
        roughness: 1.0,
        emissive_color: emissive,
        emissive_strength: 4.0,
        lobe_flags,
        ..Default::default()
    }
}

const FRONT_POS: Vec3 = Vec3::new(0.0, 0.0, 1.0);
const BACK_POS: Vec3 = Vec3::new(1.0, 0.0, -1.0);

/// A pixel inside BOTH spheres' screen footprints (between the projected
/// centres, on the shared y=0 row).
fn overlap_pixel() -> (u32, u32) {
    let (fx, fy) = project(FRONT_POS);
    let (bx, _) = project(BACK_POS);
    ((fx + bx) / 2, fy)
}

fn assert_red_dominant(px: [u8; 3], label: &str) {
    assert!(
        px[0] > 150 && px[2] < 90,
        "{label}: expected red-dominant pixel, got {px:?}"
    );
}

fn assert_blue_dominant(px: [u8; 3], label: &str) {
    assert!(
        px[2] > 150 && px[0] < 90,
        "{label}: expected blue-dominant pixel, got {px:?}"
    );
}

/// Depth correctness, way 1: a DEFERRED sphere in front must occlude a FORWARD
/// sphere behind it in their overlap (the forward pipeline depth-tests against
/// the loaded G-buffer depth), while the forward sphere still renders in its
/// exclusive region.
#[test]
fn deferred_front_occludes_forward_behind() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let pixels = render_spheres(
        gpu,
        &[
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0], 0),
                position: FRONT_POS,
                route: Route::Deferred,
            },
            SphereSpec {
                material: emissive_material([0.0, 0.0, 1.0], MATERIAL_FLAG_SPECULAR),
                position: BACK_POS,
                route: Route::ForwardPbr,
            },
        ],
        true,
    );

    let (ox, oy) = overlap_pixel();
    assert_red_dominant(
        rgb_at(&pixels, ox, oy),
        "overlap: deferred (red) front sphere must occlude the forward (blue) sphere",
    );

    // The forward sphere's exclusive region (right of the front sphere's
    // silhouette) proves the forward draw actually rendered.
    let (bx, by) = project(BACK_POS);
    let exclusive_x = (bx + 8).min(VIEW - 1);
    assert_blue_dominant(
        rgb_at(&pixels, exclusive_x, by),
        "forward (blue) sphere must render in its exclusive region",
    );
}

/// Depth correctness, way 2 (swapped): a FORWARD sphere in front must cover the
/// DEFERRED sphere behind it in their overlap, while the deferred sphere still
/// renders in its exclusive region.
#[test]
fn forward_front_covers_deferred_behind() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let pixels = render_spheres(
        gpu,
        &[
            SphereSpec {
                material: emissive_material([0.0, 0.0, 1.0], MATERIAL_FLAG_SPECULAR),
                position: FRONT_POS,
                route: Route::ForwardPbr,
            },
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0], 0),
                position: BACK_POS,
                route: Route::Deferred,
            },
        ],
        true,
    );

    let (ox, oy) = overlap_pixel();
    assert_blue_dominant(
        rgb_at(&pixels, ox, oy),
        "overlap: forward (blue) front sphere must cover the deferred (red) sphere",
    );

    let (bx, by) = project(BACK_POS);
    let exclusive_x = (bx + 8).min(VIEW - 1);
    assert_red_dominant(
        rgb_at(&pixels, exclusive_x, by),
        "deferred (red) sphere must render in its exclusive region",
    );
}

/// Byte-identity guard at the renderer level: a deferred-only scene renders
/// EXACTLY the same bytes whether or not the (empty) forward_opaque_pbr pass is
/// in the graph. Materials without lobes never enter the forward list, so the
/// new pass cannot perturb existing scenes.
#[test]
fn empty_forward_pass_leaves_deferred_scene_byte_identical() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let spheres = || {
        vec![SphereSpec {
            material: ssim_sphere_material(0),
            position: Vec3::ZERO,
            route: Route::Deferred,
        }]
    };
    let without_pass = render_spheres(gpu, &spheres(), false);
    let with_pass = render_spheres(gpu, &spheres(), true);
    assert_eq!(
        without_pass, with_pass,
        "adding the empty forward_opaque_pbr pass must not change a deferred-only scene"
    );
}

// ---------------------------------------------------------------------------
// 3b. Anisotropic specular lobe (B8) GPU behaviour
// ---------------------------------------------------------------------------
