use super::*;

#[test]
fn live_varied_per_material_params_gpu_driven_pixel_identical() {
    if !assert_bindless_features_or_skip() {
        return;
    }

    let start = std::time::Instant::now();

    // A 2x2 albedo with four clearly distinct texels so tiling/offset select
    // different texels (top-left magenta, top-right cyan, bottom-left orange,
    // bottom-right white). The exact bytes are irrelevant to the equivalence
    // proof (both paths sample the SAME texture with matched samplers); they
    // only make the textured-with-tiling draw a real, non-uniform image.
    const TL: [u8; 4] = [230, 20, 230, 255];
    const TR: [u8; 4] = [20, 230, 230, 255];
    const BL: [u8; 4] = [240, 140, 20, 255];
    const BR: [u8; 4] = [250, 250, 250, 255];

    // Materials (indices): 0 tinted-solid, 1 tiled-quad, 2 no-texture-coloured,
    // 3 cutoff-solid (all eligible), 4 unloaded (INELIGIBLE leftover).
    let materials = [
        // 0: non-white base_color over a solid RED albedo => tinted red.
        MaterialSpec {
            albedo: Albedo::Solid(RED),
            base_color: [0.4, 0.7, 1.0, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        // 1: 2x2 albedo with non-identity tiling + offset (white base colour so
        // the sampled texels show through).
        MaterialSpec {
            albedo: Albedo::Quad([TL, TR, BL, BR]),
            base_color: [1.0, 1.0, 1.0, 1.0],
            tiling: [2.0, 2.0],
            offset: [0.25, 0.5],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        // 2: NO texture, coloured base_color => flat colour (has_texture = 0).
        MaterialSpec {
            albedo: Albedo::None,
            base_color: [0.2, 0.9, 0.35, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        // 3: alpha-CUTOFF over a solid BLUE albedo. Albedo alpha is 1.0 > 0.5,
        // so nothing is discarded -- but the draw uses the cutoff path and its
        // params carry alpha_cutoff = 0.5, proving cutoff materials are eligible
        // and reproduced.
        MaterialSpec {
            albedo: Albedo::Solid(BLUE),
            base_color: [1.0, 1.0, 1.0, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Cutoff(0.5),
        },
        // 4: INELIGIBLE leftover -- albedo never loads, tinted base_color so its
        // legacy (white-fallback, has_texture = 0) output is a distinct colour.
        MaterialSpec {
            albedo: Albedo::Unloaded,
            base_color: [0.9, 0.2, 0.7, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
    ];

    // Four eligible draws (one per varied material) on a non-overlapping grid,
    // mixing both meshes; one ineligible leftover; one culled (eligible
    // material) far outside the frustum.
    let eligible: [SceneItem; 4] = [
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(-1.6, 1.2, 0.0),
        }, // small tinted-solid
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(0.0, 1.2, 0.0),
        }, // large tiled-quad
        SceneItem {
            mesh: 0,
            material: 2,
            position: Vec3::new(1.6, 1.2, 0.0),
        }, // small no-texture
        SceneItem {
            mesh: 1,
            material: 3,
            position: Vec3::new(-1.6, -1.2, 0.0),
        }, // large cutoff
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

    // --- Each eligible (GPU-driven) instance is covered and MATCHES legacy
    // there. These went through the bindless batch with per-material params in
    // the flag-on render; matching legacy proves each param dimension
    // (base_color / tiling+offset / has_texture=0 / cutoff) reproduced exactly.
    let mut seen: Vec<[u8; 4]> = Vec::new();
    for item in &eligible {
        let (sx, sy) = project(item.position);
        let px = at(&gpu_driven, sx, sy);
        assert!(
            !channels_close(px, clear_rgba, 6),
            "eligible varied instance (mesh {}, material {}) at ({sx},{sy}) should be covered, got {px:?}",
            item.mesh,
            item.material
        );
        assert_eq!(
            px,
            at(&legacy, sx, sy),
            "eligible varied instance (mesh {}, material {}) at ({sx},{sy}) must match legacy",
            item.mesh,
            item.material
        );
        seen.push(px);
    }
    // The four varied materials should not all collapse to one colour (they use
    // genuinely different params); at least two distinct centre colours.
    let distinct = seen.iter().any(|a| !channels_close(*a, seen[0], 12));
    assert!(
        distinct,
        "varied eligible instances should show distinct colours, got {seen:?}"
    );

    // --- The tiled-quad instance (material 1) samples a non-uniform 2x2 albedo
    // with tiling/offset; confirm its centre is non-clear and matches legacy
    // (already covered above) -- the byte-equality is the real proof the tiling
    // path is identical between legacy group-3 and bindless.
    let (qx, qy) = project(eligible[1].position);
    assert_eq!(
        at(&gpu_driven, qx, qy),
        at(&legacy, qx, qy),
        "tiled-quad instance must match legacy at its centre"
    );

    // --- The INELIGIBLE leftover is covered (non-clear) in both and matches
    // legacy (it rendered via the legacy leftover loop in the flag-on pass).
    let (ix, iy) = project(ineligible.position);
    assert!(
        !channels_close(at(&gpu_driven, ix, iy), clear_rgba, 6),
        "ineligible (unloaded-albedo) leftover at ({ix},{iy}) should be covered, got {:?}",
        at(&gpu_driven, ix, iy)
    );
    assert_eq!(
        at(&gpu_driven, ix, iy),
        at(&legacy, ix, iy),
        "ineligible leftover at ({ix},{iy}) must render identically (legacy path) in both renders"
    );

    // --- The culled instance's projected centre is clear in BOTH images.
    let (cx, cy) = project(culled.position);
    assert!(
        channels_close(at(&legacy, cx, cy), clear_rgba, 6)
            && channels_close(at(&gpu_driven, cx, cy), clear_rgba, 6),
        "culled instance at ({cx},{cy}) should be clear in both images"
    );

    // --- Bounded non-clear coverage in the GPU-driven image.
    let covered = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| !channels_close(at(&gpu_driven, x, y), clear_rgba, 6))
        .count();
    assert!(
        covered > 0 && (covered as u32) < width * height,
        "GPU-driven varied image should have bounded non-clear coverage, got {covered}/{}",
        width * height
    );

    // --- THE equivalence assertion: byte-for-byte identical framebuffers across
    // the all-legacy render and the (GPU-driven varied-eligible + legacy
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
        "live varied-material legacy vs GPU-driven differ at {diff_count} pixel(s); first at {:?} \
         (legacy={:?}, gpu_driven={:?})",
        first_diff.map(|d| (d.0, d.1)),
        first_diff.map(|d| d.2),
        first_diff.map(|d| d.3),
    );

    eprintln!(
        "production_gpu_driven_equivalence_live (varied): legacy == gpu_driven, \
         4 varied eligible (tint / tiling+offset / no-texture / cutoff) batched + \
         1 ineligible (unloaded) leftover, 1 culled, {covered} covered px, ran in {:.2?}",
        start.elapsed()
    );
}
