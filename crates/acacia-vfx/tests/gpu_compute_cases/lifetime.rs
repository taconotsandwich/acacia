/// LUT tap ages plus off-tap values that exercise interpolation.
fn over_lifetime_test_ages() -> Vec<f32> {
    let mut ages: Vec<f32> = (0..16).map(|i| i as f32 / 15.0).collect();
    // Off-tap values that fall between LUT taps (exercise the mix()).
    ages.extend_from_slice(&[0.05, 0.17, 0.33, 0.5, 0.66, 0.81, 0.97]);
    ages
}

/// Reconstruct `sample(t)` the way the sim shader samples the 16-tap LUT: take the
/// two CPU samples at the taps bracketing `t` and `mix()` between them. This is
/// the EXACT value the GPU should produce (the shader bakes `sample` at the taps,
/// then mixes), so the GPU readback must match this to floating-point precision.
/// `f` maps a normalized `t` to the sampled value (scalar or a vector component).
fn lut_reconstruct(t: f32, f: impl Fn(f32) -> f32) -> f32 {
    let last = (LUT_TAPS - 1) as f32;
    let x = t.clamp(0.0, 1.0) * last;
    let lo = x.floor();
    let hi = (lo + 1.0).min(last);
    let frac = x - lo;
    let a = f(lo / last);
    let b = f(hi / last);
    a + (b - a) * frac
}

/// Seed `ages.len()` live particles, slot `i` with `age = ages[i]`, lifetime 1.0
/// (so `life_t == age`), a known velocity, and white color / size 1 / rotation 0
/// as the pre-modifier baseline.
fn seed_aged_particles(ages: &[f32]) -> Vec<ParticleGpu> {
    ages.iter()
        .enumerate()
        .map(|(i, &age)| ParticleGpu {
            position: [0.0, 0.0, 0.0],
            age,
            velocity: [1.0, -2.0, 0.5],
            lifetime: 1.0,
            color: [1.0, 1.0, 1.0, 1.0],
            size: 1.0,
            rotation: 0.0,
            seed: i as u32,
            flags: PARTICLE_ALIVE,
        })
        .collect()
}

/// Build the sim pipeline for `defines`, bind (params, particles, luts), run ONE
/// sim dispatch over `particles.len()` slots with `dt`, and read the particles
/// back. Isolates the sim shader's over-lifetime LUT math with controlled ages.
fn run_sim_lut(
    gpu: &GpuDevice,
    defines: &[&str],
    particles: &[ParticleGpu],
    luts: &OverLifetimeLuts,
    dt: f32,
) -> Vec<ParticleGpu> {
    let device = gpu.device();
    let capacity = particles.len() as u32;

    let particle_buf = create_buffer(
        device,
        "olt_particles",
        bytemuck::cast_slice(particles),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );
    let params = SimParams {
        capacity,
        delta_time: dt,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "olt_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let luts_buf = create_buffer(
        device,
        "olt_luts",
        bytemuck::bytes_of(luts),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );

    // Sim bind-group layout: uniform params + read_write particles + uniform LUTs
    // (the LUT is a uniform, so the pass stays within the 4-storage downlevel cap).
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("olt_sim_bgl"),
        entries: &[uniform_entry(0), storage_entry(1, false), uniform_entry(2)],
    });
    let module = shader_module(device, "vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, defines);
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("olt_sim_pl"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("olt_sim"),
        layout: Some(&pipeline_layout),
        module: &module,
        entry_point: Some("cs_main"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("olt_sim_bg"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: particle_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: luts_buf.as_entire_binding(),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("olt_sim_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("olt_sim_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(capacity.div_ceil(64), 1, 1);
    }
    gpu.submit(encoder.finish());

    readback_particles(gpu, &particle_buf, capacity as usize)
}

#[test]
fn gpu_size_over_lifetime_matches_curve_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::{Curve, CurveKey};

    let Some(gpu) = try_init_gpu() else { return };

    // A non-monotonic size curve (grow then shrink) so the LUT must track shape,
    // not just endpoints.
    let curve = Curve::from_keys(vec![
        CurveKey::new(0.0, 0.2_f32),
        CurveKey::new(0.35, 1.5),
        CurveKey::new(1.0, 0.4),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::SizeOverLifetime {
            curve: curve.clone(),
        }],
        ..Default::default()
    };
    let luts = OverLifetimeLuts::from_effect(&effect);

    let ages = over_lifetime_test_ages();
    let particles = seed_aged_particles(&ages);
    // dt == 0 so life_t == seeded age exactly.
    let out = run_sim_lut(gpu, &[MOD_SIZE_OVER_LIFETIME], &particles, &luts, 0.0);

    // (1) The GPU value must MATCH the 16-tap LUT reconstruction of the curve to
    //     floating-point precision (the shader bakes `curve.sample` at the taps,
    //     then mixes — exactly what `lut_reconstruct` computes).
    // (2) That LUT reconstruction tracks the true `curve.sample` within a
    //     documented fidelity bound: a piecewise-linear curve re-sampled on a
    //     1/15 grid only deviates near key corners that fall between taps.
    let recon_eps = 1e-4_f32;
    let fidelity_eps = 0.06_f32;
    for (i, p) in out.iter().enumerate() {
        let t = ages[i];
        let lut_ref = lut_reconstruct(t, |s| curve.sample(s));
        assert!(
            (p.size - lut_ref).abs() <= recon_eps,
            "size at t={t}: GPU {} vs LUT reconstruction {lut_ref} (eps {recon_eps})",
            p.size
        );
        assert!(
            (lut_ref - curve.sample(t)).abs() <= fidelity_eps,
            "size LUT fidelity at t={t}: reconstruction {lut_ref} vs CPU {} (eps {fidelity_eps})",
            curve.sample(t)
        );
    }
    // Endpoints are exact LUT taps -> match the CPU sample very tightly.
    assert!((out[0].size - curve.sample(0.0)).abs() < 1e-5);
    assert!((out[15].size - curve.sample(1.0)).abs() < 1e-5);

    eprintln!(
        "gpu_size_over_lifetime_matches_curve_on_gpu: ran on {:?}; {} ages, size == \
         LUT reconstruction (<= {recon_eps}), reconstruction tracks curve (<= {fidelity_eps})",
        gpu.adapter_info().backend,
        ages.len(),
    );
}

#[test]
fn gpu_rotation_over_lifetime_is_absolute_set_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::gpu::variant::MOD_ROTATION_OVER_LIFETIME;
    use acacia_vfx::{Curve, CurveKey};

    let Some(gpu) = try_init_gpu() else { return };

    // Rotation curve 0 -> PI (radians). The CPU SETS rotation = curve(t)
    // (absolute), it does NOT integrate an angular velocity — the GPU stand-in
    // used to do `rotation += dt`, which this test would catch.
    let curve = Curve::from_keys(vec![
        CurveKey::new(0.0, 0.0_f32),
        CurveKey::new(1.0, std::f32::consts::PI),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::RotationOverLifetime {
            curve: curve.clone(),
        }],
        ..Default::default()
    };
    let luts = OverLifetimeLuts::from_effect(&effect);

    let ages = over_lifetime_test_ages();
    let mut particles = seed_aged_particles(&ages);
    // Seed a NON-zero starting rotation: an absolute SET must overwrite it
    // (an integrate-style `rotation += ...` would carry this seed through).
    for p in &mut particles {
        p.rotation = 1.234;
    }
    // dt == 0: life_t == age. A linear curve with both keys on LUT taps (0 and 1)
    // reconstructs exactly, so the tolerance is tight.
    let out = run_sim_lut(gpu, &[MOD_ROTATION_OVER_LIFETIME], &particles, &luts, 0.0);

    let eps = 1e-4_f32;
    for (i, p) in out.iter().enumerate() {
        let t = ages[i];
        // Linear 0->PI: curve.sample(t) == PI * t, reconstructed exactly on taps.
        let expected = curve.sample(t);
        assert!(
            (p.rotation - expected).abs() <= eps,
            "rotation-over-lifetime at t={t}: GPU {} vs CPU curve {expected} \
             (absolute set, not integrate)",
            p.rotation
        );
    }
    // The seeded 1.234 was overwritten (absolute set): t=0 -> 0, not 1.234.
    assert!(
        out[0].rotation.abs() < 1e-5,
        "t=0 rotation set to curve(0)=0"
    );

    eprintln!(
        "gpu_rotation_over_lifetime_is_absolute_set_on_gpu: ran on {:?}; {} ages, \
         rotation = curve(t) (absolute), seed overwritten",
        gpu.adapter_info().backend,
        ages.len(),
    );
}

#[test]
fn gpu_color_over_lifetime_matches_gradient_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::{CurveKey, Gradient};
    use glam::Vec4;

    let Some(gpu) = try_init_gpu() else { return };

    // Red (opaque) -> green (mid) -> blue (transparent): every RGBA channel varies
    // over life, so a single-channel stand-in could not pass.
    let gradient = Gradient::from_keys(vec![
        CurveKey::new(0.0, Vec4::new(1.0, 0.0, 0.0, 1.0)),
        CurveKey::new(0.5, Vec4::new(0.0, 1.0, 0.0, 0.5)),
        CurveKey::new(1.0, Vec4::new(0.0, 0.0, 1.0, 0.0)),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::ColorOverLifetime {
            gradient: gradient.clone(),
        }],
        ..Default::default()
    };
    let luts = OverLifetimeLuts::from_effect(&effect);

    let ages = over_lifetime_test_ages();
    let particles = seed_aged_particles(&ages);
    let out = run_sim_lut(gpu, &[MOD_COLOR_OVER_LIFETIME], &particles, &luts, 0.0);

    // Per channel: GPU == LUT reconstruction (tight), and the reconstruction
    // tracks the true gradient within a documented fidelity bound. The mid key
    // (t=0.5) sits between LUT taps 7 (0.467) and 8 (0.533), so the green peak of
    // 1.0 reconstructs to ~0.933 there — the worst-case 16-tap error for this
    // gradient's slopes, which the bound covers.
    let recon_eps = 1e-4_f32;
    let fidelity_eps = 0.08_f32;
    for (i, p) in out.iter().enumerate() {
        let t = ages[i];
        let expected = gradient.sample(t);
        for c in 0..4 {
            let lut_ref = lut_reconstruct(t, |s| gradient.sample(s)[c]);
            assert!(
                (p.color[c] - lut_ref).abs() <= recon_eps,
                "color at t={t} ch{c}: GPU {} vs LUT reconstruction {lut_ref} (eps {recon_eps})",
                p.color[c]
            );
            assert!(
                (lut_ref - expected[c]).abs() <= fidelity_eps,
                "color LUT fidelity at t={t} ch{c}: reconstruction {lut_ref} vs CPU {} (eps {fidelity_eps})",
                expected[c]
            );
        }
    }
    // The fade is real: t=0 opaque, t=1 fully transparent (the old stand-in faded
    // white linearly and never produced this RGB ramp).
    assert!((out[0].color[3] - 1.0).abs() < 1e-5, "t=0 alpha opaque");
    assert!(out[15].color[3].abs() < 1e-5, "t=1 alpha transparent");
    assert!(
        out[0].color[0] > 0.9 && out[15].color[2] > 0.9,
        "red -> blue"
    );

    eprintln!(
        "gpu_color_over_lifetime_matches_gradient_on_gpu: ran on {:?}; {} ages, RGBA == \
         LUT reconstruction (<= {recon_eps}), reconstruction tracks gradient (<= {fidelity_eps})",
        gpu.adapter_info().backend,
        ages.len(),
    );
}

#[test]
fn gpu_velocity_over_lifetime_matches_curve_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::{Curve, CurveKey};
    use glam::Vec3;

    let Some(gpu) = try_init_gpu() else { return };

    // A Vec3 velocity-offset curve that varies per axis over life.
    let curve = Curve::from_keys(vec![
        CurveKey::new(0.0, Vec3::new(0.0, 0.0, 0.0)),
        CurveKey::new(0.5, Vec3::new(4.0, -3.0, 1.0)),
        CurveKey::new(1.0, Vec3::new(0.0, 6.0, -2.0)),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::VelocityOverLifetime {
            curve: curve.clone(),
        }],
        ..Default::default()
    };
    let luts = OverLifetimeLuts::from_effect(&effect);

    let ages = over_lifetime_test_ages();
    let particles = seed_aged_particles(&ages);
    // dt == 0: VelocityOverLifetime is `vel += curve(t)` (NOT scaled by dt), and
    // position does not integrate, so the read-back velocity is exactly
    // base_velocity + curve(life_t) applied once.
    let base_vel = particles[0].velocity; // same for every seeded particle
    let out = run_sim_lut(gpu, &[MOD_VELOCITY_OVER_LIFETIME], &particles, &luts, 0.0);

    // Per axis: GPU velocity == base + LUT-reconstructed curve offset (tight), and
    // the reconstruction tracks the true Vec3 curve within a fidelity bound. The
    // mid key (t=0.5) sits between LUT taps 7 (0.467) and 8 (0.533); the steepest
    // axis (y, peaking at -3 with a ~18/unit slope swing) reconstructs to ~-2.6
    // there — the worst-case 16-tap error for these magnitudes, which the bound
    // covers. The tight `recon_eps` is the load-bearing correctness check; this
    // looser bound just documents the LUT's approximation fidelity.
    let recon_eps = 1e-4_f32;
    let fidelity_eps = 0.5_f32;
    let axis = |off: glam::Vec3, a: usize| [off.x, off.y, off.z][a];
    for (i, p) in out.iter().enumerate() {
        let t = ages[i];
        let off = curve.sample(t);
        for (a, base_velocity) in base_vel.iter().copied().enumerate() {
            let lut_off = lut_reconstruct(t, |s| axis(curve.sample(s), a));
            let expected = base_velocity + lut_off;
            assert!(
                (p.velocity[a] - expected).abs() <= recon_eps,
                "velocity at t={t} axis {a}: GPU {} vs base + LUT reconstruction {expected} \
                 (eps {recon_eps})",
                p.velocity[a]
            );
            assert!(
                (lut_off - axis(off, a)).abs() <= fidelity_eps,
                "velocity LUT fidelity at t={t} axis {a}: reconstruction {lut_off} vs CPU {} \
                 (eps {fidelity_eps})",
                axis(off, a)
            );
        }
    }
    // At t=0 the curve is zero, so velocity is unchanged from the seed.
    for (velocity, base_velocity) in out[0].velocity.iter().zip(base_vel.iter()) {
        assert!(
            (velocity - base_velocity).abs() < 1e-5,
            "t=0 velocity offset is zero"
        );
    }

    eprintln!(
        "gpu_velocity_over_lifetime_matches_curve_on_gpu: ran on {:?}; {} ages, vel == \
         base + LUT reconstruction (<= {recon_eps}), reconstruction tracks curve (<= {fidelity_eps})",
        gpu.adapter_info().backend,
        ages.len(),
    );
}

// Small assertion helpers (kept local so the bounds read clearly above).
fn prop_le(value: f32, bound: f32, what: &str) {
    assert!(value <= bound, "{what}: {value} must be <= {bound}");
}
fn prop_ge(value: f32, bound: f32, what: &str) {
    assert!(value >= bound, "{what}: {value} must be >= {bound}");
}
fn prop_close(value: f32, target: f32, eps: f32, what: &str) {
    assert!(
        (value - target).abs() <= eps,
        "{what}: {value} must be within {eps} of {target}"
    );
}
