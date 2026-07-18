use super::*;

#[test]
fn hiz_trace_skips_empty_space_and_finds_known_reflector() {
    let Some(gpu) = try_init_gpu() else { return };

    let w = 64u32;
    let h = 64u32;
    let thickness = 0.5f32;
    let max_distance = 8.0f32;
    let fov_y = std::f32::consts::FRAC_PI_3;
    let aspect = w as f32 / h as f32;
    let (near, far) = (0.1f32, 100.0f32);
    let proj = Mat4::perspective_rh(fov_y, aspect, near, far);
    let inv_proj = proj.inverse();

    // --- Build the reflector and its reflected ray (view space). ---
    // Choose the reflector pixel and depth, then reconstruct its view position
    // from the TEXEL CENTRE exactly as the shader does (`reconstruct_view_pos`
    // at (px+0.5)/dims). Deriving the ray from a hand-picked view point instead
    // would diverge from the GPU by a sub-texel projection offset and miss.
    let reflector_px = 9u32;
    let reflector_py = 32u32; // centre row: view y = 0 so y conventions coincide
    let seed_vp = Vec3::new(-2.0, 0.0, -5.0);
    let reflector_depth = project_to_uv(proj, seed_vp).z;
    let reflector_uv = Vec2::new(
        (reflector_px as f32 + 0.5) / w as f32,
        (reflector_py as f32 + 0.5) / h as f32,
    );
    let reflector_vp = reconstruct_view_pos(inv_proj, reflector_uv, reflector_depth);
    // World normal (identity camera => view normal). Tilted +x/+z so the
    // reflected ray sweeps rightward and slightly toward the camera.
    let normal = Vec3::new(1.0, 0.0, 1.2).normalize();
    let view_dir = reflector_vp.normalize();
    let reflect_dir = view_dir - 2.0 * normal.dot(view_dir) * normal;

    // `max_distance` is chosen so the ray endpoint stays in FRONT of the camera
    // (view Z < 0): the shader rejects rays whose endpoint is behind the camera
    // (w <= 0) as a miss. reflector view Z ~= -5 and reflect_dir.z ~= +0.54, so
    // any distance < ~9.3 keeps the endpoint in front; 8.0 leaves margin while
    // still over-shooting the on-screen path (the ray exits the screen at
    // t ~= 4 view-space units, well before the band is reached at t ~= 2.4).
    assert!(
        reflector_vp.z + reflect_dir.z * max_distance < -1e-2,
        "fixture invalid: ray endpoint must stay in front of the camera"
    );

    // Walk the reflected ray; collect the on-screen pixels it crosses.
    let mut on_path: Vec<(f32, u32, u32, f32)> = Vec::new();
    let steps = 192;
    for i in 1..=steps {
        let t = max_distance * (i as f32) / (steps as f32);
        let p = reflector_vp + reflect_dir * t;
        let u = project_to_uv(proj, p);
        if u.x > 0.04 && u.x < 0.96 && u.y > 0.04 && u.y < 0.96 && u.z > 0.04 && u.z < 0.999 {
            let px = (u.x * w as f32) as u32;
            let py = (u.y * h as f32) as u32;
            on_path.push((t, px, py, p.z));
        }
    }
    assert!(
        on_path.len() >= 8,
        "fixture invalid: reflected ray must stay on-screen for many steps, got {}",
        on_path.len()
    );

    // Target wall band: take the column the ray reaches near the middle of its
    // on-screen path. Its surface sits `thickness*0.4` behind the ray's view Z
    // there, so the view-space hit window fires when the ray crosses the band.
    let mid = on_path[on_path.len() / 2];
    let (_, mid_px, _, ray_view_z_at_target) = mid;
    let target_px = mid_px.clamp(1, w - 2);
    let target_surf_view_z = ray_view_z_at_target - thickness * 0.4;
    // Representative band NDC (centre row) for the gap-ordering assertion.
    let target_depth =
        ndc_for_pixel_view_z(proj, inv_proj, w, h, target_px, h / 2, target_surf_view_z);

    // Far background: a wide empty band the ray must skip. Its view-space depth
    // is far enough that `ray.z - bg.z` exceeds thickness everywhere, so a
    // correct trace never latches onto it.
    let bg_depth = ndc_for_pixel_view_z(proj, inv_proj, w, h, w / 2, h / 2, -60.0);
    assert!(
        target_px > reflector_px + 6,
        "fixture invalid: need a wide empty gap between reflector ({reflector_px}) and target ({target_px})"
    );
    assert!(
        bg_depth > reflector_depth && bg_depth > target_depth,
        "fixture invalid: background must be farther (larger NDC) than reflector/target"
    );

    // --- Assemble textures. ---
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let npix = (w * h) as usize;
    let mut depth = vec![bg_depth; npix];
    let mut normals = vec![[0.0f32, 0.0, 1.0, 0.0]; npix]; // background normals (unused)
    let mut mr = vec![[0u8, 255u8]; npix]; // background roughness=1 -> SSR skips it
    let mut hdr = vec![[0.02f32, 0.02, 0.02, 1.0]; npix]; // dim background HDR

    let ridx = (reflector_py * w + reflector_px) as usize;
    depth[ridx] = reflector_depth;
    normals[ridx] = [normal.x, normal.y, normal.z, 0.0];
    mr[ridx] = [255, 0]; // metallic, roughness 0 -> SSR traces this pixel

    // The TARGET wall: a full vertical band (column) of nearer texels with a
    // distinctive HDR colour. A band (vs a single texel) makes the test robust
    // to the reflected ray's small vertical drift -- whatever row the ray is on
    // when it reaches x = target_px, it crosses the wall. The band is set at the
    // target surface view Z on every row (per-row NDC), and given high
    // roughness so SSR reads its colour but never traces FROM it.
    let target_color = [0.0f32, 0.0, 1.0, 1.0]; // pure blue, unlike dim grey bg / env
    for ty in 0..h {
        let idx = (ty * w + target_px) as usize;
        depth[idx] = ndc_for_pixel_view_z(proj, inv_proj, w, h, target_px, ty, target_surf_view_z);
        hdr[idx] = target_color;
        mr[idx] = [0, 255];
    }

    let depth_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_depth",
        w,
        h,
        wgpu::TextureFormat::R32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, &textures, depth_h, w, h, &depth);
    let normal_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_normal",
        w,
        h,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rgba16f(gpu, &textures, normal_h, w, h, &normals);
    let mr_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_mr",
        w,
        h,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rg8(gpu, &textures, mr_h, w, h, &mr);
    let hdr_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_hdr",
        w,
        h,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    upload_rgba16f(gpu, &textures, hdr_h, w, h, &hdr);
    let ssr_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_result",
        w,
        h,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
    );

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let cam = world.spawn();
    world.add_component(
        cam,
        Camera3D {
            projection: Projection::Perspective {
                fov_y,
                aspect,
                near,
                far,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    world.add_component(cam, GlobalTransform3D::identity());
    world.insert_resource(RenderTargetSettings::default());
    // No skybox: the env fallback is the neutral-grey default (mag ~0.5*fade),
    // distinct from the pure-blue target so a hit is unambiguous.

    // CPU reference: a faithful port of `trace_hiz` (screen clip + mip-chain
    // DDA over a CPU-built min-depth pyramid). Used to (a) prove the fixture
    // yields a hit and (b) assert the GPU lands on the same target column. Both
    // also confirm the trace skipped the empty background (descends only where
    // the pyramid carries the nearer band).
    let (ref_hit, ref_cell, ref_max_mip) = cpu_hiz_reference(
        proj,
        inv_proj,
        w,
        h,
        &depth,
        reflector_vp,
        reflect_dir,
        max_distance,
        thickness,
    );
    assert!(
        ref_hit,
        "CPU HiZ reference must hit the target band for this fixture"
    );
    assert!(
        ref_max_mip >= 3,
        "reference must ascend to coarse mips, proving empty-space skipping (got {ref_max_mip})"
    );
    assert_eq!(
        ref_cell.0, target_px,
        "CPU reference must hit the target column x={target_px}, got x={}",
        ref_cell.0
    );

    let mut graph = RenderGraph::new(w, h);
    graph.import_texture("depth_linear", depth_h);
    graph.import_texture("normal", normal_h);
    graph.import_texture("metallic_roughness", mr_h);
    graph.import_texture("hdr", hdr_h);
    graph.import_texture("ssr_result", ssr_h);
    SsrFeature::with_config(SsrConfig {
        max_steps: 64,
        thickness,
        max_distance,
        enabled: true,
        history_weight: 0.85,
    })
    .build(&mut graph, &world);
    graph.set_output("hdr");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("hiz ssr graph should execute");

    let pixels = read_rgba16f(gpu, &textures, ssr_h, w, h);
    let reflector_out = pixels[ridx];

    // The reflector pixel must reflect the BLUE target wall: blue channel
    // dominates, red/green near zero. A false hit on the far background would
    // be near-black; an env fallback would be balanced grey; a hit on the wrong
    // (red/green) channel would mean the trace landed elsewhere.
    assert!(
        reflector_out[2] > 0.5,
        "reflector pixel should reflect the blue target wall (skip empty bg, descend to reflector); got {reflector_out:?}"
    );
    assert!(
        reflector_out[2] > reflector_out[0] + 0.3 && reflector_out[2] > reflector_out[1] + 0.3,
        "reflected colour must be blue-dominant (the target wall), not grey env or dark bg; got {reflector_out:?}"
    );

    // Negative control: a background pixel far from the reflector path is high
    // roughness -> SSR writes zero there (proves we are reading a real trace,
    // not uniform fill).
    let ctrl = pixels[(2 * w + 2) as usize];
    let ctrl_mag = (ctrl[0] * ctrl[0] + ctrl[1] * ctrl[1] + ctrl[2] * ctrl[2]).sqrt();
    assert!(
        ctrl_mag < 1e-3,
        "high-roughness background pixel must be zero; got {ctrl:?}"
    );

    // Sanity: finite output everywhere.
    assert!(
        pixels.iter().all(|p| p.iter().all(|c| c.is_finite())),
        "ssr_result has non-finite pixels"
    );
}
