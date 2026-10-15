use super::*;
use glam::{Vec2, Vec3};

/// A 3D buffer holding `count` particles that have travelled along +X for
/// the whole of their recorded history, one unit per step.
fn moving_particles(count: u32) -> ParticleBuffer<Vec3> {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(count);
    buf.enable_trail();
    for i in 0..count {
        buf.push(Vec3::new(0.0, i as f32 * 10.0, 0.0), Vec3::X, 1.0);
    }
    for step in 1..TRAIL_SAMPLES {
        for (i, position) in buf.positions_mut().iter_mut().enumerate() {
            *position = Vec3::new(step as f32, i as f32 * 10.0, 0.0);
        }
        // A non-positive interval shifts the history once per call.
        buf.record_trail(1.0, 0.0);
    }
    buf
}

fn edge_width(vertices: &[VfxGeometryVertex], first: usize) -> f32 {
    (Vec3::from(vertices[first + 1].position) - Vec3::from(vertices[first].position)).length()
}

#[test]
fn trail_geometry_emits_one_strip_per_particle() {
    let buf = moving_particles(3);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
    assert_eq!(vertices.len(), 3 * TRAIL_VERTICES_PER_PARTICLE);
    assert_eq!(indices.len(), 3 * TRAIL_INDICES_PER_PARTICLE);
}

#[test]
fn trail_geometry_is_a_connected_strip() {
    let buf = moving_particles(1);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
    // Segment j's far edge and segment j+1's near edge must be the *same*
    // two vertices, which is what makes the ribbon connected rather than a
    // row of separate quads.
    for j in 0..TRAIL_SAMPLES - 2 {
        let seg = &indices[j * 6..j * 6 + 6];
        let next = &indices[(j + 1) * 6..(j + 1) * 6 + 6];
        assert_eq!(seg[2], next[0], "segment {j} far edge != next near edge");
        assert_eq!(
            seg[4], next[1],
            "segment {j} far edge pair != next near pair"
        );
        assert!(
            seg.iter().all(|i| (*i as usize) < vertices.len()),
            "segment {j} indexes past the vertex list"
        );
    }
}

#[test]
fn trail_ribbon_is_widened_across_the_view_axis() {
    let buf = moving_particles(1);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
    // Newest sample: the two edges straddle the particle position, offset
    // perpendicular to travel (+X) and to the view axis (+Z) — i.e. along Y.
    let left = Vec3::from(vertices[0].position);
    let right = Vec3::from(vertices[1].position);
    let head = buf.trails().expect("trail enabled")[0][0];
    assert!(
        ((left + right) * 0.5 - head).length() < 1e-5,
        "ribbon edges must straddle the particle: {left} .. {right} vs {head}"
    );
    let across = right - left;
    assert!(across.length() > 0.0, "ribbon must have width");
    assert!(across.x.abs() < 1e-5, "width must not run along travel");
    assert!(
        across.z.abs() < 1e-5,
        "width must not run along the view axis"
    );
}

#[test]
fn trail_ribbon_fades_out_at_the_tail() {
    let buf = moving_particles(1);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
    let tail = TRAIL_VERTICES_PER_PARTICLE - 2;
    assert_eq!(vertices[tail].color[3], 0.0, "tail must fade out");
    assert!(vertices[0].color[3] > 0.0, "head must be opaque");
    assert!(
        (edge_width(&vertices, 0) - edge_width(&vertices, tail)).abs() < 1e-5,
        "the plain ribbon keeps its full width"
    );
}

#[test]
fn trail_width_follows_the_style_along_the_ribbon() {
    let buf = moving_particles(1);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let style = TrailStyle {
        facing: Vec3::Z,
        width: &|_, t| 1.0 - t,
        order: &[],
        to_world: &|sample| sample,
    };
    build_trail_ribbons(&buf, &style, &mut vertices, &mut indices);
    let tail = TRAIL_VERTICES_PER_PARTICLE - 2;
    assert!((edge_width(&vertices, 0) - 1.0).abs() < 1e-5);
    assert!(
        edge_width(&vertices, tail) < 1e-6,
        "tail width reaches zero"
    );
}

#[test]
fn trail_ribbons_follow_the_given_order() {
    let buf = moving_particles(3);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let style = TrailStyle {
        facing: Vec3::Z,
        width: &|_, _| 1.0,
        order: &[2, 0, 1],
        to_world: &|sample| sample,
    };
    build_trail_ribbons(&buf, &style, &mut vertices, &mut indices);
    let head_y = |ribbon: usize| {
        let first = ribbon * TRAIL_VERTICES_PER_PARTICLE;
        (vertices[first].position[1] + vertices[first + 1].position[1]) * 0.5
    };
    // Particle i sits at y = 10 * i.
    assert!((head_y(0) - 20.0).abs() < 1e-4);
    assert!((head_y(1) - 0.0).abs() < 1e-4);
    assert!((head_y(2) - 10.0).abs() < 1e-4);
}

#[test]
fn trail_samples_move_to_world_space() {
    let buf = moving_particles(1);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let shift = Vec3::new(0.0, 0.0, -5.0);
    let style = TrailStyle {
        facing: Vec3::Z,
        width: &|_, _| 1.0,
        order: &[],
        to_world: &|sample| sample + shift,
    };
    build_trail_ribbons(&buf, &style, &mut vertices, &mut indices);
    for vertex in &vertices {
        assert!((vertex.position[2] + 5.0).abs() < 1e-5);
    }
}

#[test]
fn trail_ribbon_width_follows_the_authored_particle_size() {
    let mut buf = moving_particles(1);
    buf.enable_size();
    buf.sizes_mut().expect("size enabled")[0] = 4.0;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
    let width = (Vec3::from(vertices[1].position) - Vec3::from(vertices[0].position)).length();
    assert!(
        (width - 4.0).abs() < 1e-5,
        "head ribbon must be one particle size across, got {width}"
    );
}

#[test]
fn trail_geometry_without_recorded_history_is_empty() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
    buf.push(Vec3::ZERO, Vec3::X, 1.0);
    let mut vertices = vec![VfxGeometryVertex {
        position: [9.0, 9.0, 9.0],
        uv: [0.0, 0.0],
        color: [1.0; 4],
    }];
    let mut indices = vec![7u32];
    build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
    assert!(vertices.is_empty(), "stale vertices must be cleared");
    assert!(indices.is_empty(), "stale indices must be cleared");
}

#[test]
fn trail_geometry_widens_a_motionless_particle() {
    // A particle that has not moved has no travel direction; the ribbon
    // must still have width rather than collapsing into an invisible line.
    let mut buf = ParticleBuffer::<Vec2>::with_capacity(1);
    buf.enable_trail();
    buf.push(Vec2::ZERO, Vec2::ZERO, 1.0);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_trail_geometry(&buf, Vec3::Z, &mut vertices, &mut indices);
    assert_eq!(vertices.len(), TRAIL_VERTICES_PER_PARTICLE);
    let width = (Vec3::from(vertices[1].position) - Vec3::from(vertices[0].position)).length();
    assert!(
        width > 0.0,
        "a motionless particle still needs ribbon width"
    );
}
