/// The +Y axis along which the directional shapes open.
const SHAPE_UP: [f32; 3] = [0.0, 1.0, 0.0];

/// Spawn `spawn_n` particles for an emitter `shape` (kind + packed params) into a
/// fresh buffer set, run ONE production frame (spawn -> sim -> compact) with
/// `dt == 0` so the read-back position equals the spawn position exactly (no
/// `vel*dt` integration drift), and return the live particles' `(position,
/// velocity)`. `emitter_position` is the origin so the local shape position is
/// the world position; `speed` is fixed so `velocity == dir * speed` and the
/// direction can be recovered by `velocity / speed`.
fn spawn_shape_readback(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    shape_kind: ShapeKind,
    shape_params: [f32; 4],
    speed: f32,
    spawn_n: u32,
) -> Vec<([f32; 3], [f32; 3])> {
    let device = gpu.device();
    let queue = gpu.queue();
    const CAP: u32 = 4096;

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    let params = SimParams {
        capacity: CAP,
        spawn_count: spawn_n,
        // dt == 0: the sim pass ages by 0 and integrates `position += vel*0`, so
        // the read-back position is exactly the spawn position (the shape sample).
        delta_time: 0.0,
        elapsed: 0.0,
        // Fixed speed in x/y; long lifetime in z/w so nothing dies before readback.
        speed_lifetime_range: [speed, speed, 1_000.0, 1_000.0],
        spawn_base_seed: 0x5EED_1234,
        shape_kind: shape_kind as u32,
        shape_params,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "shape_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    // Analytic shapes never read the mesh buffer (mesh_triangle_count == 0); bind
    // the dummy so the layout is satisfied.
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("shape_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        &buffers,
        &params_buf,
        &mesh,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());

    readback_particles(gpu, &buffers.buffer_b, CAP as usize)
        .iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .map(|p| (p.position, p.velocity))
        .collect()
}

/// Spawn `spawn_n` particles for a `MeshSurface` emitter whose surface sampling
/// data is `mesh_data`, run ONE production frame (`dt == 0` so the read-back
/// position is exactly the spawn sample), and return the live particles'
/// `(position, velocity)`. The mesh triangle buffer is built + cached through the
/// production [`GpuParticleState::mesh_buffer`] path (so the cache + packing are
/// exercised end to end), and `SimParams::mesh_triangle_count` is set from it.
fn spawn_mesh_surface_readback(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    state: &mut acacia_vfx::GpuParticleState,
    mesh_id: acacia_core::AssetId,
    mesh_data: &MeshSampleData,
    speed: f32,
    spawn_n: u32,
) -> Vec<([f32; 3], [f32; 3])> {
    let device = gpu.device();
    let queue = gpu.queue();
    const CAP: u32 = 4096;

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    // Build (or reuse) the cached GPU triangle buffer for this mesh id.
    let mesh = state.mesh_buffer(device, mesh_id, mesh_data);
    // No over-lifetime modifier here: bind a zeroed LUT (never sampled).
    let luts = dummy_luts_buffer(device);

    let params = SimParams {
        capacity: CAP,
        spawn_count: spawn_n,
        delta_time: 0.0,
        elapsed: 0.0,
        speed_lifetime_range: [speed, speed, 1_000.0, 1_000.0],
        spawn_base_seed: 0x5EED_1234,
        shape_kind: ShapeKind::MeshSurface as u32,
        mesh_triangle_count: mesh.triangle_count,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "mesh_shape_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("mesh_shape_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        &buffers,
        &params_buf,
        &mesh.buffer,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());

    readback_particles(gpu, &buffers.buffer_b, CAP as usize)
        .iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .map(|p| (p.position, p.velocity))
        .collect()
}

/// Vector length of a `[f32; 3]`.
fn len3(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Dot product of two `[f32; 3]`.
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[test]
fn gpu_spawn_sphere_shape_within_radius_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);

    let radius = 3.5_f32;
    let speed = 2.0_f32;
    let spawn_n = 2048u32;
    let out = spawn_shape_readback(
        gpu,
        &pipelines,
        ShapeKind::Sphere,
        [radius, 0.0, 0.0, 0.0],
        speed,
        spawn_n,
    );
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");

    // Same bound as the CPU `sphere_positions_within_radius` proptest: every
    // position lies inside the sphere (volume-uniform spawn).
    let mut max_r = 0.0_f32;
    let mut min_r = f32::MAX;
    for (pos, vel) in &out {
        let r = len3(*pos);
        prop_le(r, radius + 1e-3, "sphere position within radius");
        max_r = max_r.max(r);
        min_r = min_r.min(r);
        // Velocity = outward unit direction * speed.
        let s = len3(*vel);
        prop_close(s, speed, 1e-3, "sphere |velocity| == speed");
    }
    // Sanity that the distribution actually fills the volume (not all clustered at
    // the origin): the farthest sample reaches well past the mid-radius, and the
    // nearest is well inside — i.e. the cbrt radius scaling spread the points.
    assert!(
        max_r > radius * 0.7,
        "sphere spawn should reach near the surface; max_r = {max_r}, radius = {radius}"
    );
    assert!(
        min_r < radius * 0.5,
        "sphere spawn should populate the interior; min_r = {min_r}"
    );

    eprintln!(
        "gpu_spawn_sphere_shape_within_radius_on_gpu: ran on {:?}; {} particles, \
         radius bound {radius}, observed r in [{min_r:.3}, {max_r:.3}]",
        gpu.adapter_info().backend,
        out.len(),
    );
}

#[test]
fn gpu_spawn_cone_shape_within_angle_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);

    let angle = std::f32::consts::FRAC_PI_6; // 30 degrees half-angle
    let radius = 0.75_f32;
    let speed = 4.0_f32;
    let spawn_n = 2048u32;
    let out = spawn_shape_readback(
        gpu,
        &pipelines,
        ShapeKind::Cone,
        [angle, radius, 0.0, 0.0],
        speed,
        spawn_n,
    );
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");

    let cos_angle = angle.cos();
    let mut max_disk_r = 0.0_f32;
    let mut max_dot = -1.0_f32;
    for (pos, vel) in &out {
        // Position is on the base disk (y == 0) within the disk radius — the CPU
        // cone samples the XZ base disk only.
        prop_close(
            pos[1],
            0.0,
            1e-3,
            "cone position on the base plane (y == 0)",
        );
        let disk_r = (pos[0] * pos[0] + pos[2] * pos[2]).sqrt();
        prop_le(
            disk_r,
            radius + 1e-3,
            "cone position within base-disk radius",
        );
        max_disk_r = max_disk_r.max(disk_r);

        // Direction stays within the half-angle of +Y: same invariant as the CPU
        // `cone_directions_within_angle` proptest (dir·+Y >= cos(half_angle)).
        let speed_len = len3(*vel);
        prop_close(speed_len, speed, 1e-3, "cone |velocity| == speed");
        let dir = [vel[0] / speed_len, vel[1] / speed_len, vel[2] / speed_len];
        let d = dot3(dir, SHAPE_UP);
        prop_ge(
            d,
            cos_angle - 1e-3,
            "cone direction within the half-angle of +Y",
        );
        max_dot = max_dot.max(d);
    }
    assert!(
        max_disk_r > radius * 0.6,
        "cone base disk should be populated near its rim; max_disk_r = {max_disk_r}"
    );

    eprintln!(
        "gpu_spawn_cone_shape_within_angle_on_gpu: ran on {:?}; {} particles, \
         half-angle {angle:.3} (cos {cos_angle:.3}), max dir·+Y = {max_dot:.4}, \
         max disk r = {max_disk_r:.3} (radius {radius})",
        gpu.adapter_info().backend,
        out.len(),
    );
}

#[test]
fn gpu_spawn_box_shape_within_extents_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);

    let he = [1.0_f32, 2.0, 3.0];
    let speed = 5.0_f32;
    let spawn_n = 2048u32;
    let out = spawn_shape_readback(
        gpu,
        &pipelines,
        ShapeKind::Box,
        [he[0], he[1], he[2], 0.0],
        speed,
        spawn_n,
    );
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");

    // Same bound as the CPU `box_face_normals_are_unit_axis` test: positions are
    // within the half-extents and the direction is a unit axis (face normal).
    let mut max_abs = [0.0_f32; 3];
    for (pos, vel) in &out {
        for axis in 0..3 {
            prop_le(
                pos[axis].abs(),
                he[axis] + 1e-3,
                "box position within half-extents",
            );
            max_abs[axis] = max_abs[axis].max(pos[axis].abs());
        }
        // Velocity = a unit face normal * speed: |velocity| == speed and the
        // normalized direction has exactly one non-zero (±1) component.
        let s = len3(*vel);
        prop_close(s, speed, 1e-3, "box |velocity| == speed");
        let dir = [vel[0] / s, vel[1] / s, vel[2] / s];
        let nonzero = (0..3).filter(|&a| dir[a].abs() > 1e-3).count();
        assert_eq!(
            nonzero, 1,
            "box direction must be an axis-aligned face normal, got {dir:?}"
        );
    }
    for axis in 0..3 {
        assert!(
            max_abs[axis] > he[axis] * 0.6,
            "box spawn should fill axis {axis} toward its extent; max_abs = {} he = {}",
            max_abs[axis],
            he[axis]
        );
    }

    eprintln!(
        "gpu_spawn_box_shape_within_extents_on_gpu: ran on {:?}; {} particles, \
         half-extents {he:?}, observed max |pos| {max_abs:?}",
        gpu.adapter_info().backend,
        out.len(),
    );
}

// ---------------------------------------------------------------------------
// 7. Spawn-time MeshSurface shape sampling parity (mesh upload + GPU sampling)
// ---------------------------------------------------------------------------
//
// The GPU spawn kernel's MeshSurface case (`particle_spawn.wgsl`) ports the CPU
// `MeshSampleData::sample` (shape.rs): pick a triangle by an area-weighted binary
// search over the cumulative-area prefix sums, sample uniform barycentric
// coordinates (the CPU reflection method), interpolate the position, and use the
// normalized interpolated vertex normal as the direction. The triangle data is
// uploaded once per mesh through the production `GpuParticleState::mesh_buffer`
// cache. As with the analytic shapes, the GPU drives randomness from a per-thread
// HASHED seed (not the CPU's sequential `Rng`), so this asserts the SAME bounds
// the CPU `mesh_surface_samples_on_quad` test asserts (every spawn lies ON the
// mesh surface with the face normal) — statistical/bounds parity, NOT per-particle
// equality.
