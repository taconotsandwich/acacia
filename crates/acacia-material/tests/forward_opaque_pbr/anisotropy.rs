use super::*;

fn aniso_sphere_material(strength: f32, rotation: f32) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.85, 0.85, 0.85, 1.0],
        metallic: 1.0,
        roughness: 0.45,
        anisotropy_strength: strength,
        anisotropy_rotation: rotation,
        lobe_flags: MATERIAL_FLAG_ANISOTROPY,
        ..Default::default()
    }
}

/// Bounding box (min_x, min_y, max_x, max_y inclusive) of the pixels whose
/// Rec.709 luminance is at least `frac` of the image's peak luminance. Returns
/// `None` when the image is entirely black.
fn bright_bbox(pixels: &[u8], frac: f32) -> Option<(u32, u32, u32, u32)> {
    let lum = |p: [u8; 3]| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
    let mut peak = 0.0f32;
    for y in 0..VIEW {
        for x in 0..VIEW {
            peak = peak.max(lum(rgb_at(pixels, x, y)));
        }
    }
    if peak <= 0.0 {
        return None;
    }
    let thresh = peak * frac;
    let mut bbox: Option<(u32, u32, u32, u32)> = None;
    for y in 0..VIEW {
        for x in 0..VIEW {
            if lum(rgb_at(pixels, x, y)) >= thresh {
                bbox = Some(match bbox {
                    None => (x, y, x, y),
                    Some((minx, miny, maxx, maxy)) => {
                        (minx.min(x), miny.min(y), maxx.max(x), maxy.max(y))
                    }
                });
            }
        }
    }
    bbox
}

/// Highlight extent as (width, height) in pixels from the thresholded bounding
/// box, and the signed elongation `width / height` (> 1 = wider than tall).
fn highlight_dims(pixels: &[u8]) -> (f32, f32) {
    let (x0, y0, x1, y1) = bright_bbox(pixels, 0.5).expect("a specular highlight must be present");
    ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32)
}

/// A strongly anisotropic highlight is measurably more elongated than the
/// isotropic one rendered from the same material with strength 0. Both share
/// the forward path and every other parameter, so the only difference is the
/// anisotropic GGX lobe stretching the highlight along the surface tangent.
#[test]
fn anisotropic_highlight_stretches_vs_isotropic() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let iso = render_spheres(
        gpu,
        &[SphereSpec {
            material: aniso_sphere_material(0.0, 0.0),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );
    let aniso = render_spheres(
        gpu,
        &[SphereSpec {
            material: aniso_sphere_material(0.9, 0.0),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );

    let (iw, ih) = highlight_dims(&iso);
    let (aw, ah) = highlight_dims(&aniso);
    // Elongation measured as the aspect ratio of the longer over the shorter
    // side, so the assertion is agnostic to which screen axis the tangent maps
    // onto.
    let iso_elong = iw.max(ih) / iw.min(ih);
    let aniso_elong = aw.max(ah) / aw.min(ah);
    eprintln!(
        "anisotropy stretch: iso bbox {iw}x{ih} (elong {iso_elong:.3}), \
         aniso bbox {aw}x{ah} (elong {aniso_elong:.3})"
    );
    // The isotropic highlight is close to round; the anisotropic one is clearly
    // stretched. A comfortable margin keeps the guard robust to the ~31px
    // sphere's integer-pixel bounding-box quantization.
    assert!(
        iso_elong < 1.35,
        "isotropic highlight should be roughly round (elong {iso_elong:.3})"
    );
    assert!(
        aniso_elong > iso_elong + 0.4,
        "anisotropic highlight ({aniso_elong:.3}) should be clearly more elongated \
         than the isotropic one ({iso_elong:.3})"
    );
}

/// Rotating the anisotropy direction by pi/2 swaps the stretch axis: whichever
/// screen dimension the highlight was longer along at rotation 0, it becomes
/// longer along the perpendicular dimension at rotation pi/2.
#[test]
fn anisotropy_rotation_swaps_stretch_axis() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let rot0 = render_spheres(
        gpu,
        &[SphereSpec {
            material: aniso_sphere_material(0.9, 0.0),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );
    let rot90 = render_spheres(
        gpu,
        &[SphereSpec {
            material: aniso_sphere_material(0.9, std::f32::consts::FRAC_PI_2),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );

    let (w0, h0) = highlight_dims(&rot0);
    let (w90, h90) = highlight_dims(&rot90);
    // Signed aspect (width / height): > 1 means the highlight is wider than
    // tall. A pi/2 rotation must flip which side of 1.0 the aspect lands on.
    let aspect0 = w0 / h0;
    let aspect90 = w90 / h90;
    eprintln!(
        "anisotropy rotation: rot0 bbox {w0}x{h0} (aspect {aspect0:.3}), \
         rot90 bbox {w90}x{h90} (aspect {aspect90:.3})"
    );
    // Both must be visibly elongated (not near-square, which would make the
    // axis ambiguous).
    assert!(
        (aspect0 - 1.0).abs() > 0.25,
        "rot0 highlight should be clearly elongated (aspect {aspect0:.3})"
    );
    assert!(
        (aspect90 - 1.0).abs() > 0.25,
        "rot90 highlight should be clearly elongated (aspect {aspect90:.3})"
    );
    // The stretch axis swaps: the aspect crosses 1.0 between the two rotations.
    assert!(
        (aspect0 > 1.0) != (aspect90 > 1.0),
        "pi/2 rotation must swap the stretch axis: rot0 aspect {aspect0:.3}, \
         rot90 aspect {aspect90:.3}"
    );
}
