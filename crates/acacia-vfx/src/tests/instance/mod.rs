use super::*;
use glam::{Vec2, Vec3};

#[test]
fn size_and_align_are_pinned() {
    assert_eq!(std::mem::size_of::<ParticleInstance3D>(), 52);
    assert_eq!(std::mem::align_of::<ParticleInstance3D>(), 4);
}

#[test]
fn pack_color_white_and_black() {
    assert_eq!(pack_color(Vec4::ONE), 0xFFFF_FFFF);
    assert_eq!(pack_color(Vec4::new(0.0, 0.0, 0.0, 0.0)), 0x0000_0000);
    // Opaque black: alpha byte set, rgb zero.
    assert_eq!(pack_color(Vec4::new(0.0, 0.0, 0.0, 1.0)), 0xFF00_0000);
}

#[test]
fn pack_color_channel_order_is_rgba_low_to_high() {
    // Pure red -> low byte only.
    assert_eq!(pack_color(Vec4::new(1.0, 0.0, 0.0, 0.0)), 0x0000_00FF);
    // Pure green -> second byte.
    assert_eq!(pack_color(Vec4::new(0.0, 1.0, 0.0, 0.0)), 0x0000_FF00);
    // Pure blue -> third byte.
    assert_eq!(pack_color(Vec4::new(0.0, 0.0, 1.0, 0.0)), 0x00FF_0000);
    // Pure alpha -> high byte.
    assert_eq!(pack_color(Vec4::new(0.0, 0.0, 0.0, 1.0)), 0xFF00_0000);
}

#[test]
fn pack_color_clamps_out_of_range() {
    // Negative and >1 channels clamp to [0, 255].
    let packed = pack_color(Vec4::new(-1.0, 2.0, 0.5, 10.0));
    let c = unpack_color(packed);
    assert_eq!(c.x, 0.0);
    assert_eq!(c.y, 1.0);
    assert!((c.z - 128.0 / 255.0).abs() < 1e-6);
    assert_eq!(c.w, 1.0);
}

#[test]
fn pack_unpack_round_trips_within_8bit() {
    // A spread of values should round-trip to within one 8-bit step.
    let cases = [
        Vec4::new(0.0, 0.25, 0.5, 0.75),
        Vec4::new(0.1, 0.2, 0.3, 0.4),
        Vec4::new(0.95, 0.05, 0.6, 1.0),
        Vec4::new(1.0, 1.0, 1.0, 1.0),
    ];
    let eps = 1.0 / 255.0 + 1e-6;
    for c in cases {
        let back = unpack_color(pack_color(c));
        assert!((back.x - c.x).abs() <= eps, "r {c:?} -> {back:?}");
        assert!((back.y - c.y).abs() <= eps, "g {c:?} -> {back:?}");
        assert!((back.z - c.z).abs() <= eps, "b {c:?} -> {back:?}");
        assert!((back.w - c.w).abs() <= eps, "a {c:?} -> {back:?}");
    }
}

#[test]
fn uv_rect_full_when_grid_degenerate() {
    assert_eq!(uv_rect_for_frame(0, 0, 4), FULL_UV_RECT);
    assert_eq!(uv_rect_for_frame(3, 4, 0), FULL_UV_RECT);
}

#[test]
fn uv_rect_first_frame_top_left_cell() {
    // 4x4 grid, frame 0 -> top-left quarter-width cell.
    let r = uv_rect_for_frame(0, 4, 4);
    assert_eq!(r, [0.0, 0.0, 0.25, 0.25]);
}

#[test]
fn uv_rect_advances_row_major() {
    // 4 columns, 2 rows. Frame 5 = row 1, col 1.
    let r = uv_rect_for_frame(5, 4, 2);
    let cw = 0.25;
    let ch = 0.5;
    assert!((r[0] - cw).abs() < 1e-6, "u0");
    assert!((r[1] - ch).abs() < 1e-6, "v0");
    assert!((r[2] - 2.0 * cw).abs() < 1e-6, "u1");
    assert!((r[3] - 2.0 * ch).abs() < 1e-6, "v1");
}

#[test]
fn uv_rect_clamps_overflow_frame() {
    // 2x2 grid has 4 frames; frame 99 clamps to the last (index 3).
    let last = uv_rect_for_frame(3, 2, 2);
    let clamped = uv_rect_for_frame(99, 2, 2);
    assert_eq!(last, clamped);
}

#[test]
fn uv_rect_huge_grid_does_not_overflow() {
    // 65536 * 65536 overflows u32; the saturating multiply must not panic
    // and still returns a finite, in-bounds UV rect.
    let r = uv_rect_for_frame(0, 65536, 65536);
    assert!(r.iter().all(|c| c.is_finite()));
    assert!((r[0] - 0.0).abs() < 1e-9 && (r[1] - 0.0).abs() < 1e-9);
}

#[test]
fn build_instances_count_matches_live_particles() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(8);
    buf.push(Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO, 1.0);
    buf.push(Vec3::new(4.0, 5.0, 6.0), Vec3::ZERO, 1.0);
    let instances = build_instances(&buf, None);
    assert_eq!(instances.len(), 2);
    assert_eq!(instances[0].position, [1.0, 2.0, 3.0]);
    assert_eq!(instances[1].position, [4.0, 5.0, 6.0]);
}

#[test]
fn build_instances_into_reuses_output_capacity() {
    let mut large = ParticleBuffer::<Vec3>::with_capacity(8);
    large.push(Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO, 1.0);
    large.push(Vec3::new(4.0, 5.0, 6.0), Vec3::ZERO, 1.0);

    let mut out = Vec::new();
    build_instances_into(&large, None, &mut out);
    assert_eq!(out.len(), 2);
    let capacity = out.capacity();
    assert!(capacity >= 2);

    let mut small = ParticleBuffer::<Vec3>::with_capacity(1);
    small.push(Vec3::new(7.0, 8.0, 9.0), Vec3::ZERO, 1.0);
    build_instances_into(&small, None, &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out.capacity(), capacity);
    assert_eq!(out[0].position, [7.0, 8.0, 9.0]);
}

#[test]
fn build_instances_uses_defaults_when_optional_fields_off() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    let instances = build_instances(&buf, None);
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].size, DEFAULT_PARTICLE_SIZE);
    assert_eq!(instances[0].color, DEFAULT_PARTICLE_COLOR);
    assert_eq!(instances[0].rotation, 0.0);
    assert_eq!(instances[0].uv_rect, FULL_UV_RECT);
}

#[test]
fn build_instances_reads_optional_fields_when_enabled() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
    buf.enable_size();
    buf.enable_color();
    buf.enable_rotation();
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    buf.sizes_mut().unwrap()[0] = 3.5;
    buf.colors_mut().unwrap()[0] = Vec4::new(1.0, 0.0, 0.0, 1.0);
    buf.rotations_mut().unwrap()[0] = 0.75;

    let instances = build_instances(&buf, None);
    assert_eq!(instances[0].size, 3.5);
    assert_eq!(
        instances[0].color,
        pack_color(Vec4::new(1.0, 0.0, 0.0, 1.0))
    );
    assert_eq!(instances[0].rotation, 0.75);
}

#[test]
fn build_instances_uv_rect_from_sheet_frame() {
    // Buffer with custom_data slot[0] = frame index, 4x4 sheet grid.
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
    buf.enable_custom_data();
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    buf.custom_data_mut().unwrap()[0][0] = 5.0; // frame 5

    let instances = build_instances(&buf, Some((4, 4)));
    assert_eq!(instances[0].uv_rect, uv_rect_for_frame(5, 4, 4));
    // Sanity: frame 5 in a 4-wide grid is row 1, col 1.
    assert_eq!(instances[0].uv_rect, [0.25, 0.25, 0.5, 0.5]);
}

#[test]
fn build_instances_full_uv_when_grid_but_no_custom_data() {
    // Sheet grid supplied but the buffer never enabled custom_data: full rect.
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    let instances = build_instances(&buf, Some((4, 4)));
    assert_eq!(instances[0].uv_rect, FULL_UV_RECT);
}

#[test]
fn build_instances_2d_lands_on_z_zero_plane() {
    let mut buf = ParticleBuffer::<Vec2>::with_capacity(2);
    buf.push(Vec2::new(7.0, 8.0), Vec2::ZERO, 1.0);
    let instances = build_instances(&buf, None);
    assert_eq!(instances[0].position, [7.0, 8.0, 0.0]);
}

#[test]
fn vertex_layout_stride_matches_struct_size() {
    let layout = vertex_buffer_layout();
    assert_eq!(layout.array_stride, 52);
    assert_eq!(layout.step_mode, VertexStepMode::Instance);
    assert_eq!(layout.attributes.len(), 6);
    // Velocity sits past location 7, which the geometry stream's color uses.
    let velocity = layout.attributes.last().expect("velocity attribute");
    assert_eq!((velocity.offset, velocity.shader_location), (40, 8));
}

#[test]
fn instances_carry_each_particle_velocity() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
    buf.push(Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0), 1.0);
    let instances = build_instances(&buf, None);
    assert_eq!(instances[0].velocity, [1.0, 2.0, 3.0]);
}
