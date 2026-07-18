use super::*;

fn clearcoat_sphere_material(clearcoat: f32) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.25, 0.12, 0.1, 1.0],
        metallic: 0.0,
        // A broad, dim base highlight (rough 0.7) under a much tighter coat
        // highlight (rough 0.25). The coat stays wide enough to land on several
        // pixels of the ~34px sphere yet clearly distinct from the base lobe.
        roughness: 0.7,
        clearcoat,
        clearcoat_roughness: 0.25,
        lobe_flags: MATERIAL_FLAG_CLEARCOAT,
        ..Default::default()
    }
}

pub(super) fn luminance(px: [u8; 3]) -> f32 {
    0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32
}

/// GPU proof of the clearcoat lobe: a clearcoat=1 low-roughness sphere shows a
/// bright secondary specular highlight that the same base material without a
/// coat (clearcoat=0) does not, while the rest of the sphere stays
/// structurally similar (the coat only perturbs a small region).
#[test]
fn clearcoat_adds_secondary_highlight() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let plain = render_spheres(
        gpu,
        &[SphereSpec {
            material: clearcoat_sphere_material(0.0),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );
    let coated = render_spheres(
        gpu,
        &[SphereSpec {
            material: clearcoat_sphere_material(1.0),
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
        "uncoated sphere must cover the centre pixel"
    );
    assert_ne!(
        rgb_at(&coated, cx, cy),
        [0, 0, 0],
        "coated sphere must cover the centre pixel"
    );

    // The coat adds a bright secondary highlight: measure the largest per-pixel
    // luminance increase and the size of the brightened region.
    let mut max_increase = 0.0f32;
    let mut brightened_pixels = 0u32;
    for y in 0..VIEW {
        for x in 0..VIEW {
            let delta = luminance(rgb_at(&coated, x, y)) - luminance(rgb_at(&plain, x, y));
            if delta > max_increase {
                max_increase = delta;
            }
            if delta > 20.0 {
                brightened_pixels += 1;
            }
        }
    }
    eprintln!(
        "clearcoat highlight: max_increase={max_increase:.1}, brightened_pixels={brightened_pixels}"
    );
    assert!(
        max_increase > 40.0,
        "clearcoat must add a visible secondary highlight (max luminance increase {max_increase:.1})"
    );
    assert!(
        brightened_pixels >= 3,
        "clearcoat highlight must brighten a region, not a single fluke pixel \
         (brightened {brightened_pixels} pixels)"
    );

    // Structural similarity elsewhere: the coat perturbs only a small region,
    // so the two images stay broadly similar.
    let plain_img = rgba_to_rgb_image(&plain);
    let coated_img = rgba_to_rgb_image(&coated);
    let similarity =
        image_compare::rgb_similarity_structure(&Algorithm::MSSIMSimple, &plain_img, &coated_img)
            .expect("MSSIM compare on equal-size images");
    eprintln!("clearcoat SSIM(plain, coated) = {:.6}", similarity.score);
    assert!(
        similarity.score >= 0.80,
        "clearcoat should preserve overall structure (SSIM {:.6})",
        similarity.score
    );
}
