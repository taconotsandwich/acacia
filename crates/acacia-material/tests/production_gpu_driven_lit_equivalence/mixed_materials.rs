use super::*;

#[test]
fn live_lit_and_unlit_gpu_driven_coexist_pixel_identical() {
    if !assert_bindless_features_or_skip() {
        return;
    }
    let start = std::time::Instant::now();

    // Materials: 0/1 eligible UNLIT (RED/BLUE), 2/3 LIT (RED/BLUE).
    let materials = [
        MaterialSpec::unlit_solid(RED),
        MaterialSpec::unlit_solid(BLUE),
        MaterialSpec::lit_solid(RED),
        MaterialSpec::lit_solid(BLUE),
    ];

    // Two eligible unlit draws (top row) + two lit draws (bottom row), all at
    // non-overlapping positions, plus one culled unlit far outside the frustum.
    let unlit_items: [SceneItem; 2] = [
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(-1.6, 1.2, 0.0),
        },
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(1.6, 1.2, 0.0),
        },
    ];
    let lit_items: [SceneItem; 2] = [
        SceneItem {
            mesh: 1,
            material: 2,
            position: Vec3::new(-1.6, -1.2, 0.0),
        },
        SceneItem {
            mesh: 0,
            material: 3,
            position: Vec3::new(1.6, -1.2, 0.0),
        },
    ];
    let culled = SceneItem {
        mesh: 0,
        material: 0,
        position: Vec3::new(100.0, 0.0, 0.0),
    };
    let mut items: Vec<SceneItem> = unlit_items.to_vec();
    items.extend_from_slice(&lit_items);
    items.push(culled);

    let lights = [LightSpec::Directional {
        dir: Vec3::new(0.0, 0.0, -1.0),
        color: Vec3::new(1.0, 1.0, 1.0),
        intensity: 1.5,
    }];

    // All-legacy reference.
    let Some(legacy) = render_scene(&items, &materials, &lights, false, false) else {
        return;
    };
    // Coexisting: unlit GPU-driven ON (claims cull), lit GPU-driven ON too (but
    // yields to unlit this frame and renders lit via the legacy sub-pass).
    let Some(coexist) = render_scene(&items, &materials, &lights, true, true) else {
        return;
    };

    let (at, project, clear_rgba) = pixel_helpers();

    // Every unlit instance is covered in the coexisting image and matches legacy.
    for item in &unlit_items {
        let (sx, sy) = project(item.position);
        assert!(
            !channels_close(at(&coexist, sx, sy), clear_rgba, 6),
            "unlit instance at ({sx},{sy}) should be covered in coexisting image, got {:?}",
            at(&coexist, sx, sy)
        );
        assert_eq!(
            at(&coexist, sx, sy),
            at(&legacy, sx, sy),
            "unlit (GPU-driven) instance at ({sx},{sy}) must match legacy"
        );
    }
    // Every lit instance is covered in the coexisting image and matches legacy
    // (the lit sub-pass still fired even though unlit went GPU-driven).
    for item in &lit_items {
        let (sx, sy) = project(item.position);
        assert!(
            !channels_close(at(&coexist, sx, sy), clear_rgba, 6),
            "lit instance at ({sx},{sy}) should be covered in coexisting image (legacy lit sub-pass), got {:?}",
            at(&coexist, sx, sy)
        );
        assert_eq!(
            at(&coexist, sx, sy),
            at(&legacy, sx, sy),
            "lit instance at ({sx},{sy}) must match legacy (lit sub-pass not dropped)"
        );
    }

    let (cx, cy) = project(culled.position);
    assert!(
        channels_close(at(&legacy, cx, cy), clear_rgba, 6)
            && channels_close(at(&coexist, cx, cy), clear_rgba, 6),
        "culled instance at ({cx},{cy}) should be clear in both images"
    );

    assert_byte_identical(
        &legacy,
        &coexist,
        "lit+unlit coexistence legacy vs GPU-driven",
    );

    eprintln!(
        "production_gpu_driven_lit_equivalence (coexist): all-legacy == \
         (unlit GPU-driven + lit legacy sub-pass), 2 unlit + 2 lit in-frustum, 1 culled, \
         ran in {:.2?}",
        start.elapsed()
    );
}
