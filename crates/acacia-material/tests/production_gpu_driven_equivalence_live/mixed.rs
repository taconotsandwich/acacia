use super::*;

#[test]
fn live_mixed_eligible_and_ineligible_unlit_coexist_pixel_identical() {
    if !assert_bindless_features_or_skip() {
        return;
    }

    let start = std::time::Instant::now();

    // Materials: 0 = neutral RED (eligible), 1 = neutral BLUE (eligible),
    // 2 = INELIGIBLE -- its albedo never loads, so no GPU texture resolves and
    // the producer leaves it on the legacy path. Its tinted base_color makes the
    // fragment output (white-fallback, has_texture = 0 => base_color) a distinct,
    // non-clear colour. (With slice-4 per-material params a non-white base_color
    // is no longer enough to force the legacy path, so the unloaded albedo is
    // what keeps this a genuine ineligible leftover.)
    const YELLOW_TINT: [f32; 4] = [1.0, 0.78, 0.0, 1.0];
    let materials = [
        MaterialSpec::neutral(RED),
        MaterialSpec::neutral(BLUE),
        MaterialSpec {
            albedo: Albedo::Unloaded,
            base_color: YELLOW_TINT,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
    ];

    // Four eligible in-frustum draws (mixing both meshes + both neutral
    // materials) and ONE ineligible draw, all at non-overlapping screen
    // positions, plus one culled eligible draw far outside the frustum.
    let eligible: [SceneItem; 4] = [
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
    ];
    // The single ineligible (tinted) unlit opaque draw.
    let ineligible = SceneItem {
        mesh: 1,
        material: 2,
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

    let view_proj = scene_view_proj();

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

    // --- Every ELIGIBLE in-frustum instance is covered in the GPU-driven image
    // and MATCHES the legacy pixel there. In the flag-on render these went
    // through the bindless GPU-driven batch; matching legacy (where they went
    // per-entity) proves the GPU-driven path reproduced them. RED vs BLUE must
    // be visibly distinct (each sampled its own albedo via the bindless array).
    let mut red_seen: Option<[u8; 4]> = None;
    let mut blue_seen: Option<[u8; 4]> = None;
    for item in &eligible {
        let (sx, sy) = project(item.position);
        let px = at(&gpu_driven, sx, sy);
        assert!(
            !channels_close(px, clear_rgba, 6),
            "eligible instance (mesh {}, material {}) at ({sx},{sy}) should be covered, got {px:?}",
            item.mesh,
            item.material
        );
        assert_eq!(
            px,
            at(&legacy, sx, sy),
            "eligible (GPU-driven) instance (mesh {}, material {}) at ({sx},{sy}) must match legacy",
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
        "RED ({red_px:?}) and BLUE ({blue_px:?}) eligible instances should sample distinct albedos"
    );

    // --- The INELIGIBLE instance is present (non-clear) in BOTH images and the
    // GPU-driven image matches legacy there. It rendered via the legacy leftover
    // loop in the flag-on render, so this confirms the legacy path coexisted
    // with the GPU-driven batch in the same pass. Its colour must also differ
    // from the eligible RED/BLUE (a genuinely separate draw, not a batch echo).
    let (ix, iy) = project(ineligible.position);
    let ineligible_legacy = at(&legacy, ix, iy);
    let ineligible_gpu = at(&gpu_driven, ix, iy);
    assert!(
        !channels_close(ineligible_legacy, clear_rgba, 6),
        "legacy: ineligible (tinted) instance at ({ix},{iy}) should be covered, got {ineligible_legacy:?}"
    );
    assert!(
        !channels_close(ineligible_gpu, clear_rgba, 6),
        "gpu-driven: ineligible (tinted) leftover at ({ix},{iy}) should be covered (legacy path), got {ineligible_gpu:?}"
    );
    assert_eq!(
        ineligible_gpu, ineligible_legacy,
        "ineligible leftover at ({ix},{iy}) must render identically (legacy path) in both renders"
    );
    assert!(
        !channels_close(ineligible_gpu, red_px, 20) && !channels_close(ineligible_gpu, blue_px, 20),
        "ineligible (tinted, {ineligible_gpu:?}) should be visibly distinct from the eligible \
         RED ({red_px:?}) / BLUE ({blue_px:?}) instances"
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

    // --- Bounded non-clear coverage in the GPU-driven image (it drew something,
    // but not the whole frame).
    let covered = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| !channels_close(at(&gpu_driven, x, y), clear_rgba, 6))
        .count();
    assert!(
        covered > 0 && (covered as u32) < width * height,
        "GPU-driven mixed image should have bounded non-clear coverage, got {covered}/{}",
        width * height
    );

    // --- THE equivalence assertion: byte-for-byte identical framebuffers across
    // the all-legacy render and the coexisting (GPU-driven eligible + legacy
    // leftover) render.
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
        "live mixed legacy vs coexisting GPU-driven differ at {diff_count} pixel(s); first at {:?} \
         (legacy={:?}, gpu_driven={:?})",
        first_diff.map(|d| (d.0, d.1)),
        first_diff.map(|d| d.2),
        first_diff.map(|d| d.3),
    );

    eprintln!(
        "production_gpu_driven_equivalence_live (mixed): legacy == coexisting gpu_driven, \
         {} eligible (GPU-driven) + 1 ineligible (legacy leftover) in-frustum, 1 culled, \
         {covered} covered px, ran in {:.2?}",
        eligible.len(),
        start.elapsed()
    );
}
