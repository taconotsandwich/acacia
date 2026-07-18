use super::*;

fn sheen_sphere_material(sheen_color: [f32; 3]) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.12, 0.12, 0.13, 1.0],
        metallic: 0.0,
        roughness: 0.6,
        sheen_color,
        sheen_roughness: 0.3,
        lobe_flags: MATERIAL_FLAG_SHEEN,
        ..Default::default()
    }
}

/// GPU proof of the sheen lobe: a sheened sphere shows a bright grazing rim that
/// carries the sheen tint, which the same base material without sheen (black
/// tint) does not, while the sphere centre (near-normal incidence) changes far
/// less than the rim. The sheen tint is blue, so the brightened rim's blue
/// channel must rise well above its red channel.
#[test]
fn sheen_brightens_grazing_rim_with_tint() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let sheen_tint = [0.15, 0.4, 0.95];
    let plain = render_spheres(
        gpu,
        &[SphereSpec {
            material: sheen_sphere_material([0.0, 0.0, 0.0]),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );
    let sheened = render_spheres(
        gpu,
        &[SphereSpec {
            material: sheen_sphere_material(sheen_tint),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );

    // Both actually render the sphere.
    let (cx, cy) = project(Vec3::ZERO);
    assert_ne!(
        rgb_at(&plain, cx, cy),
        [0, 0, 0],
        "sheen-free sphere must cover the centre pixel"
    );
    assert_ne!(
        rgb_at(&sheened, cx, cy),
        [0, 0, 0],
        "sheened sphere must cover the centre pixel"
    );

    // Scan for the sheen rim: pixels that brightened, plus the per-channel delta
    // summed over them (to prove the tint hue).
    let mut max_increase = 0.0f32;
    let mut brightened_pixels = 0u32;
    let mut sum_dr = 0.0f32;
    let mut sum_db = 0.0f32;
    for y in 0..VIEW {
        for x in 0..VIEW {
            let p = rgb_at(&plain, x, y);
            let s = rgb_at(&sheened, x, y);
            let delta = luminance(s) - luminance(p);
            if delta > max_increase {
                max_increase = delta;
            }
            if delta > 15.0 {
                brightened_pixels += 1;
                sum_dr += s[0] as f32 - p[0] as f32;
                sum_db += s[2] as f32 - p[2] as f32;
            }
        }
    }
    eprintln!(
        "sheen rim: max_increase={max_increase:.1}, brightened_pixels={brightened_pixels}, \
         sum_dr={sum_dr:.0}, sum_db={sum_db:.0}"
    );
    assert!(
        max_increase > 24.0,
        "sheen must add a visible grazing rim (max luminance increase {max_increase:.1})"
    );
    assert!(
        brightened_pixels >= 8,
        "sheen rim must brighten a region, not a fluke pixel (brightened {brightened_pixels})"
    );
    // Tint: a blue sheen must raise blue far more than red across the rim.
    assert!(
        sum_db > sum_dr * 1.5,
        "sheen rim must carry the blue tint (sum_db {sum_db:.0} vs sum_dr {sum_dr:.0})"
    );

    // Centre stays similar: near-normal incidence gets little sheen, so the
    // centre pixel changes far less than the brightest rim pixel.
    let center_delta = luminance(rgb_at(&sheened, cx, cy)) - luminance(rgb_at(&plain, cx, cy));
    eprintln!("sheen centre delta = {center_delta:.1}");
    assert!(
        center_delta < max_increase * 0.5,
        "sheen centre must change less than the rim (centre {center_delta:.1}, rim {max_increase:.1})"
    );

    // Overall structure preserved (sheen perturbs mostly the rim).
    let plain_img = rgba_to_rgb_image(&plain);
    let sheened_img = rgba_to_rgb_image(&sheened);
    let similarity =
        image_compare::rgb_similarity_structure(&Algorithm::MSSIMSimple, &plain_img, &sheened_img)
            .expect("MSSIM compare on equal-size images");
    eprintln!("sheen SSIM(plain, sheened) = {:.6}", similarity.score);
    assert!(
        similarity.score >= 0.70,
        "sheen should preserve overall structure (SSIM {:.6})",
        similarity.score
    );
}
