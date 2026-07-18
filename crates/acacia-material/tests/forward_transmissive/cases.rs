use super::*;

#[test]
fn transmission_shows_scene_behind_glass() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let pixels = render_scene(
        gpu,
        &[
            SphereSpec {
                material: glass_material([1.0, 1.0, 1.0, 1.0], 0.05),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0]),
                position: BACK_POS,
                scale: 1.0,
                route: Route::Deferred,
            },
        ],
        GLASS_GRAPH,
    );

    let (ox, oy) = overlap_pixel();
    let through = rgb_at(&pixels, ox, oy);
    eprintln!("transmission-through: overlap pixel {through:?}");
    assert_red_dominant(
        through,
        "overlap: the red deferred sphere must shine through the clear glass",
    );

    // The red sphere's exclusive region (right of the glass silhouette)
    // proves the deferred draw itself rendered normally.
    let (bx, by) = project(BACK_POS);
    let exclusive = rgb_at(&pixels, (bx + 8).min(VIEW - 1), by);
    eprintln!("transmission-through: red exclusive pixel {exclusive:?}");
    assert_red_dominant(
        exclusive,
        "the red deferred sphere must render in its exclusive region",
    );
}

/// Beer-Lambert volume absorption: red-pass attenuation
/// (attenuation_color [0.9, 0.05, 0.05], attenuation_distance 0.1) over a
/// thickness-0.25 path crushes green (sigma_g = -ln(0.05)/0.1 ~ 30/unit,
/// exp(-30 * 0.25) ~ 5e-4) while red survives (exp(-ln(0.9)/0.1 * 0.25)
/// ~ 0.77). The SAME material with attenuation_distance 0 -- the serialized
/// form of the spec's +infinity default -- absorbs nothing.
#[test]
fn volume_absorption_tints_transmitted_light() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let volume_glass = |attenuation_distance: f32| PbrMaterial {
        thickness: 0.25,
        attenuation_color: [0.9, 0.05, 0.05],
        attenuation_distance,
        ior: 1.5,
        ..glass_material([1.0, 1.0, 1.0, 1.0], 0.05)
    };
    let scene = |attenuation_distance: f32| {
        vec![
            SphereSpec {
                material: volume_glass(attenuation_distance),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            white_backdrop(),
        ]
    };

    let absorbing = render_scene(gpu, &scene(0.1), GLASS_GRAPH);
    let clear = render_scene(gpu, &scene(0.0), GLASS_GRAPH);

    // The glass centre pixel looks straight through the volume at the white
    // backdrop (view-aligned normal: the refraction ray continues straight).
    let (gx, gy) = project(FRONT_POS);
    let absorbing_px = rgb_at(&absorbing, gx, gy);
    let clear_px = rgb_at(&clear, gx, gy);
    eprintln!("beer-lambert: absorbing centre {absorbing_px:?}, distance-0 centre {clear_px:?}");

    // Red-pass filter: green dies, red survives.
    assert!(
        absorbing_px[1] < 80,
        "absorption must crush green through the volume, got {absorbing_px:?}"
    );
    assert!(
        absorbing_px[0] > 100,
        "red must survive the red-pass volume, got {absorbing_px:?}"
    );
    assert!(
        absorbing_px[0] > absorbing_px[1] + 60,
        "transmitted light must be red-shifted, got {absorbing_px:?}"
    );
    // attenuation_distance 0 = +infinity = no absorption: white passes.
    assert!(
        clear_px[0] > 150 && clear_px[1] > 150,
        "attenuation_distance 0 must mean no absorption, got {clear_px:?}"
    );
}

/// Depth-test: an opaque DEFERRED sphere in front must occlude the glass
/// behind it in their overlap (the transmissive pipeline depth-tests against
/// the loaded G-buffer depth), while the glass still renders in its exclusive
/// region (blue-tinted backdrop light proves it). If the depth test were
/// broken, the glass would overwrite the overlap with the red light crushed
/// through its blue tint (red * 0.2), failing the red-dominance assertion.
#[test]
fn opaque_in_front_occludes_glass_behind() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let pixels = render_scene(
        gpu,
        &[
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0]),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Deferred,
            },
            SphereSpec {
                material: glass_material([0.2, 0.2, 1.0, 1.0], 0.05),
                position: BACK_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            white_backdrop(),
        ],
        GLASS_GRAPH,
    );

    let (ox, oy) = overlap_pixel();
    let overlap = rgb_at(&pixels, ox, oy);
    eprintln!("depth-test: overlap pixel {overlap:?}");
    assert_red_dominant(
        overlap,
        "overlap: the deferred (red) front sphere must occlude the glass behind it",
    );

    // The glass's exclusive region shows the white backdrop through the blue
    // tint: blue-dominant proves the transmissive draw actually rendered.
    let (bx, by) = project(BACK_POS);
    let exclusive = rgb_at(&pixels, (bx + 8).min(VIEW - 1), by);
    eprintln!("depth-test: glass exclusive pixel {exclusive:?}");
    assert!(
        exclusive[2] > exclusive[0] + 40,
        "blue-tinted glass must render in its exclusive region, got {exclusive:?}"
    );
}

/// Depth-write: transmissive surfaces are opaque geometry for depth purposes.
/// With the transparent pass in the graph, an alpha-blend draw BEHIND the
/// glass must be discarded by the depth the glass wrote; if depth-write were
/// off, the blue transparent sphere would blend over the glass in the
/// overlap. The transparent sphere's exclusive region proves it did render.
#[test]
fn glass_depth_write_discards_transparent_behind() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let transparent_blue = PbrMaterial {
        base_color: [0.0, 0.0, 1.0, 0.6],
        metallic: 0.0,
        roughness: 1.0,
        emissive_color: [0.0, 0.0, 1.0],
        emissive_strength: 4.0,
        alpha_mode: AlphaMode::Blend,
        ..Default::default()
    };
    let pixels = render_scene(
        gpu,
        &[
            SphereSpec {
                material: glass_material([1.0, 1.0, 1.0, 1.0], 0.05),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            SphereSpec {
                material: transparent_blue,
                position: BACK_POS,
                scale: 1.0,
                route: Route::Transparent,
            },
            white_backdrop(),
        ],
        GraphConfig {
            transmissive_passes: true,
            transparent_pass: true,
        },
    );

    // Overlap: the glass (showing the white backdrop) must NOT be tinted blue
    // by the transparent sphere behind it.
    let (ox, oy) = overlap_pixel();
    let overlap = rgb_at(&pixels, ox, oy);
    eprintln!("depth-write: overlap pixel {overlap:?}");
    assert!(
        (overlap[2] as i32) - (overlap[0] as i32) < 40,
        "the transparent draw behind the glass must be depth-discarded, got {overlap:?}"
    );

    // Exclusive region: the transparent sphere blends its blue over the white
    // backdrop where no glass covers it, proving the draw executed.
    let (bx, by) = project(BACK_POS);
    let exclusive = rgb_at(&pixels, (bx + 8).min(VIEW - 1), by);
    eprintln!("depth-write: transparent exclusive pixel {exclusive:?}");
    assert!(
        exclusive[2] > exclusive[0] + 40,
        "the transparent sphere must render in its exclusive region, got {exclusive:?}"
    );
}

/// Rough transmission blurs the background: the fragment reads the pyramid
/// mip proportional to its roughness, so a sharp red-sphere edge seen through
/// rough glass loses most of its gradient compared to smooth glass.
#[test]
fn rough_transmission_blurs_background() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let scene = |roughness: f32| {
        vec![
            SphereSpec {
                material: glass_material([1.0, 1.0, 1.0, 1.0], roughness),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0]),
                position: BACK_POS,
                scale: 1.0,
                route: Route::Deferred,
            },
        ]
    };
    let sharp = render_scene(gpu, &scene(0.05), GLASS_GRAPH);
    let rough = render_scene(gpu, &scene(0.8), GLASS_GRAPH);

    // Max horizontal red-channel gradient inside a window centred on the
    // glass (the red sphere's left silhouette edge crosses it). Well inside
    // the glass footprint, so glass silhouette edges never enter the metric.
    // Red channel: the edge is a pure-red emitter over black, so red carries
    // the full 0..255 swing.
    let (gx, gy) = project(FRONT_POS);
    let max_gradient = |pixels: &[u8]| {
        let mut max_grad = 0i32;
        for y in gy - 12..gy + 12 {
            for x in gx - 12..gx + 12 {
                let grad =
                    (rgb_at(pixels, x + 1, y)[0] as i32 - rgb_at(pixels, x, y)[0] as i32).abs();
                if grad > max_grad {
                    max_grad = grad;
                }
            }
        }
        max_grad
    };
    let sharp_grad = max_gradient(&sharp);
    let rough_grad = max_gradient(&rough);
    eprintln!(
        "rough transmission: sharp max gradient {sharp_grad}, rough max gradient {rough_grad}"
    );
    assert!(
        sharp_grad > 100,
        "smooth glass must show a sharp edge through it (max gradient {sharp_grad})"
    );
    assert!(
        (rough_grad as f32) < sharp_grad as f32 * 0.5,
        "rough glass must blur the edge (rough {rough_grad} vs sharp {sharp_grad})"
    );
}

/// Byte-identity guard at the renderer level: a glass-free deferred scene
/// renders EXACTLY the same bytes whether or not the scene_color_copy and
/// forward_transmissive passes are in the graph. Both passes record zero
/// commands when the transmissive draw list is empty, so existing scenes
/// cannot be perturbed.
#[test]
fn empty_transmissive_passes_leave_scene_byte_identical() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let spheres = || {
        vec![SphereSpec {
            material: PbrMaterial {
                base_color: [0.75, 0.3, 0.2, 1.0],
                metallic: 0.1,
                roughness: 0.5,
                ..Default::default()
            },
            position: Vec3::ZERO,
            scale: 1.0,
            route: Route::Deferred,
        }]
    };
    let without_passes = render_scene(
        gpu,
        &spheres(),
        GraphConfig {
            transmissive_passes: false,
            transparent_pass: false,
        },
    );
    let with_passes = render_scene(gpu, &spheres(), GLASS_GRAPH);
    assert_eq!(
        without_passes, with_passes,
        "adding the empty snapshot + transmissive passes must not change a deferred-only scene"
    );
}
