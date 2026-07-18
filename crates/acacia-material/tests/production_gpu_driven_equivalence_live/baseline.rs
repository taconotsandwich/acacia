use super::*;

#[test]
fn live_legacy_and_gpu_driven_unlit_are_pixel_identical() {
    // The GPU-driven multi-material path needs the bindless features + multi
    // draw; assert them up front so an unsupported adapter fails loudly.
    if !assert_bindless_features_or_skip() {
        return;
    }

    let start = std::time::Instant::now();

    // Six in-frustum instances on a non-overlapping 3x2 grid (mixing mesh and
    // material), plus one far outside the frustum so culling matters.
    let in_frustum: [SceneItem; 6] = [
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(-1.6, 1.2, 0.0),
        }, // small RED
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(0.0, 1.2, 0.0),
        }, // large BLUE
        SceneItem {
            mesh: 0,
            material: 1,
            position: Vec3::new(1.6, 1.2, 0.0),
        }, // small BLUE
        SceneItem {
            mesh: 1,
            material: 0,
            position: Vec3::new(-1.6, -1.2, 0.0),
        }, // large RED
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(0.0, -1.2, 0.0),
        }, // small RED
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(1.6, -1.2, 0.0),
        }, // large BLUE
    ];
    let culled = SceneItem {
        mesh: 0,
        material: 0,
        position: Vec3::new(100.0, 0.0, 0.0),
    };
    let mut items: Vec<SceneItem> = in_frustum.to_vec();
    items.push(culled);

    let view_proj = scene_view_proj();

    // Two neutral (GPU-driven-eligible) materials: RED and BLUE albedo.
    let materials = [MaterialSpec::neutral(RED), MaterialSpec::neutral(BLUE)];

    let Some(legacy) = render_scene(&items, &materials, false) else {
        return;
    };
    let Some(gpu_driven) = render_scene(&items, &materials, true) else {
        return;
    };

    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;
    let at = |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let project = |world_pos: Vec3| -> (u32, u32) {
        let clip = view_proj * world_pos.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let sx = ((ndc.x * 0.5 + 0.5) * width as f32).round() as i32;
        let sy = ((0.5 - ndc.y * 0.5) * height as f32).round() as i32;
        (
            sx.clamp(0, width as i32 - 1) as u32,
            sy.clamp(0, height as i32 - 1) as u32,
        )
    };

    let clear_rgba = [
        (CLEAR_COLOR.r * 255.0).round() as u8,
        (CLEAR_COLOR.g * 255.0).round() as u8,
        (CLEAR_COLOR.b * 255.0).round() as u8,
        255,
    ];

    // --- Non-trivial bounded coverage in the GPU-driven image.
    let covered = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| !channels_close(at(&gpu_driven, x, y), clear_rgba, 6))
        .count();
    assert!(
        covered > 0 && (covered as u32) < width * height,
        "GPU-driven image should have bounded non-clear coverage, got {covered}/{}",
        width * height
    );

    // --- Each in-frustum instance covers its projected centre with a non-clear
    // colour that MATCHES the legacy render there (the albedo is uploaded as
    // sRGB by the production texture path, so we compare against the legacy
    // bytes rather than the raw RED/BLUE constants). The RED vs BLUE materials
    // must also produce visibly distinct colours, proving each instance sampled
    // its OWN material's albedo through the bindless array.
    let mut red_seen: Option<[u8; 4]> = None;
    let mut blue_seen: Option<[u8; 4]> = None;
    for item in &in_frustum {
        let (sx, sy) = project(item.position);
        let px = at(&gpu_driven, sx, sy);
        assert!(
            !channels_close(px, clear_rgba, 6),
            "GPU-driven instance (mesh {}, material {}) at screen ({sx},{sy}) \
             should be covered, got clear {px:?}",
            item.mesh,
            item.material
        );
        assert_eq!(
            px,
            at(&legacy, sx, sy),
            "GPU-driven instance (mesh {}, material {}) at ({sx},{sy}) must match \
             the legacy pixel there",
            item.mesh,
            item.material
        );
        if item.material == 0 {
            red_seen = Some(px);
        } else {
            blue_seen = Some(px);
        }
    }
    let (red_px, blue_px) = (red_seen.unwrap(), blue_seen.unwrap());
    assert!(
        !channels_close(red_px, blue_px, 20),
        "RED-material ({red_px:?}) and BLUE-material ({blue_px:?}) instances should \
         sample visibly distinct albedos via the bindless array"
    );

    // --- The culled instance's projected centre is clear in BOTH images.
    let (cx, cy) = project(culled.position);
    assert!(
        channels_close(at(&legacy, cx, cy), clear_rgba, 6),
        "legacy: culled instance at ({cx},{cy}) should be clear, got {:?}",
        at(&legacy, cx, cy)
    );
    assert!(
        channels_close(at(&gpu_driven, cx, cy), clear_rgba, 6),
        "gpu-driven: culled instance at ({cx},{cy}) should be clear, got {:?}",
        at(&gpu_driven, cx, cy)
    );

    // --- THE equivalence assertion: byte-for-byte identical framebuffers.
    assert_eq!(
        legacy.len(),
        gpu_driven.len(),
        "framebuffer sizes must match"
    );
    let mut first_diff: Option<(u32, u32, [u8; 4], [u8; 4])> = None;
    let mut diff_count = 0u64;
    for y in 0..height {
        for x in 0..width {
            let a = at(&legacy, x, y);
            let b = at(&gpu_driven, x, y);
            if a != b {
                diff_count += 1;
                if first_diff.is_none() {
                    first_diff = Some((x, y, a, b));
                }
            }
        }
    }
    assert!(
        first_diff.is_none(),
        "live legacy vs GPU-driven differ at {diff_count} pixel(s); first at {:?} \
         (legacy={:?}, gpu_driven={:?})",
        first_diff.map(|d| (d.0, d.1)),
        first_diff.map(|d| d.2),
        first_diff.map(|d| d.3),
    );

    eprintln!(
        "production_gpu_driven_equivalence_live: live legacy == live gpu_driven, \
         {} in-frustum instances (2 meshes x 2 materials), 1 culled, \
         {covered} covered px, ran in {:.2?}",
        in_frustum.len(),
        start.elapsed()
    );
}
