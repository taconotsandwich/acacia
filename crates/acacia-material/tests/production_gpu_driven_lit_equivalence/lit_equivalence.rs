use super::*;

#[test]
fn live_legacy_and_gpu_driven_lit_are_pixel_identical() {
    if !assert_bindless_features_or_skip() {
        return;
    }
    let start = std::time::Instant::now();

    // A 2x2 albedo with four distinct texels so tiling/offset select texels.
    const TL: [u8; 4] = [230, 20, 230, 255];
    const TR: [u8; 4] = [20, 230, 230, 255];
    const BL: [u8; 4] = [240, 140, 20, 255];
    const BR: [u8; 4] = [250, 250, 250, 255];

    // Five eligible lit materials exercising every per-material param:
    //   0 tinted-solid (non-white base_color, high shininess),
    //   1 tiled-quad (2x2 albedo, non-identity tiling+offset, low shininess),
    //   2 no-texture coloured (has_texture = 0),
    //   3 cutoff-solid (alpha 1.0 > cutoff 0.5; proves cutoff reproduced),
    //   4 INELIGIBLE leftover (albedo never loads => legacy lit loop).
    let materials = [
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::Solid(RED),
            base_color: [0.4, 0.7, 1.0, 1.0],
            shininess: 96.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::Quad([TL, TR, BL, BR]),
            base_color: [1.0, 1.0, 1.0, 1.0],
            shininess: 8.0,
            tiling: [2.0, 2.0],
            offset: [0.25, 0.5],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::None,
            base_color: [0.2, 0.9, 0.35, 1.0],
            shininess: 32.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::Solid(BLUE),
            base_color: [1.0, 1.0, 1.0, 1.0],
            shininess: 48.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Cutoff(0.5),
        },
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::Unloaded,
            base_color: [0.9, 0.2, 0.7, 1.0],
            shininess: 32.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
    ];

    let eligible: [SceneItem; 4] = [
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(-1.6, 1.2, 0.0),
        },
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(0.0, 1.2, 0.0),
        },
        SceneItem {
            mesh: 0,
            material: 2,
            position: Vec3::new(1.6, 1.2, 0.0),
        },
        SceneItem {
            mesh: 1,
            material: 3,
            position: Vec3::new(-1.6, -1.2, 0.0),
        },
    ];
    let ineligible = SceneItem {
        mesh: 1,
        material: 4,
        position: Vec3::new(0.0, -1.2, 0.0),
    };
    let culled = SceneItem {
        mesh: 0,
        material: 0,
        position: Vec3::new(100.0, 0.0, 0.0),
    };
    let mut items: Vec<SceneItem> = eligible.to_vec();
    items.push(ineligible);
    items.push(culled);

    // A directional light angled toward the quads (which face +Z) so the
    // specular half-vector term is non-trivial, plus a point light off to one
    // side so its per-pixel position/attenuation differs across the frame.
    let lights = [
        LightSpec::Directional {
            dir: Vec3::new(0.3, -0.4, -1.0),
            color: Vec3::new(1.0, 0.95, 0.9),
            intensity: 2.0,
        },
        LightSpec::Point {
            position: Vec3::new(2.0, 1.5, 3.0),
            color: Vec3::new(0.6, 0.8, 1.0),
            intensity: 60.0,
            range: 30.0,
        },
    ];

    let Some(legacy) = render_scene(&items, &materials, &lights, false, false) else {
        return;
    };
    let Some(gpu_driven) = render_scene(&items, &materials, &lights, true, false) else {
        return;
    };

    let (at, project, clear_rgba) = pixel_helpers();

    // Each eligible (GPU-driven) instance is covered and MATCHES legacy there.
    let mut seen: Vec<[u8; 4]> = Vec::new();
    for item in &eligible {
        let (sx, sy) = project(item.position);
        let px = at(&gpu_driven, sx, sy);
        assert!(
            !channels_close(px, clear_rgba, 6),
            "eligible lit instance (mesh {}, material {}) at ({sx},{sy}) should be covered, got {px:?}",
            item.mesh,
            item.material
        );
        assert_eq!(
            px,
            at(&legacy, sx, sy),
            "eligible lit instance (mesh {}, material {}) at ({sx},{sy}) must match legacy",
            item.mesh,
            item.material
        );
        seen.push(px);
    }
    // The varied materials must not all collapse to one colour.
    let distinct = seen.iter().any(|a| !channels_close(*a, seen[0], 12));
    assert!(
        distinct,
        "varied eligible lit instances should show distinct colours, got {seen:?}"
    );

    // The INELIGIBLE leftover is covered in both and matches legacy.
    let (ix, iy) = project(ineligible.position);
    assert!(
        !channels_close(at(&gpu_driven, ix, iy), clear_rgba, 6),
        "ineligible lit leftover at ({ix},{iy}) should be covered, got {:?}",
        at(&gpu_driven, ix, iy)
    );
    assert_eq!(
        at(&gpu_driven, ix, iy),
        at(&legacy, ix, iy),
        "ineligible lit leftover at ({ix},{iy}) must render identically (legacy path) in both"
    );

    // The culled instance's projected centre is clear in BOTH images.
    let (cx, cy) = project(culled.position);
    assert!(
        channels_close(at(&legacy, cx, cy), clear_rgba, 6)
            && channels_close(at(&gpu_driven, cx, cy), clear_rgba, 6),
        "culled lit instance at ({cx},{cy}) should be clear in both images"
    );

    // Bounded non-clear coverage in the GPU-driven image.
    let covered = (0..VIEW_HEIGHT)
        .flat_map(|y| (0..VIEW_WIDTH).map(move |x| (x, y)))
        .filter(|&(x, y)| !channels_close(at(&gpu_driven, x, y), clear_rgba, 6))
        .count();
    assert!(
        covered > 0 && (covered as u32) < VIEW_WIDTH * VIEW_HEIGHT,
        "GPU-driven lit image should have bounded non-clear coverage, got {covered}/{}",
        VIEW_WIDTH * VIEW_HEIGHT
    );

    assert_byte_identical(&legacy, &gpu_driven, "live lit legacy vs GPU-driven");

    eprintln!(
        "production_gpu_driven_lit_equivalence: legacy == gpu_driven, 4 varied eligible \
         (tint+shininess / tiling+offset / no-texture / cutoff) batched + 1 ineligible leftover, \
         1 culled, directional + point light, {covered} covered px, ran in {:.2?}",
        start.elapsed()
    );
}
