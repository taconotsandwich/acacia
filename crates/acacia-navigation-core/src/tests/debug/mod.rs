use super::*;

#[test]
fn nav_debug_config_default_has_walkable_and_edges_enabled() {
    let cfg = NavDebugConfig::default();
    assert!(!cfg.enabled);
    assert!(cfg.flags.contains(NavDebugFlags::WALKABLE_POLYGONS));
    assert!(cfg.flags.contains(NavDebugFlags::POLYGON_EDGES));
    assert!(!cfg.flags.contains(NavDebugFlags::AREA_COLORS));
    assert!(!cfg.flags.contains(NavDebugFlags::AGENT_PATHS));
}

#[test]
fn nav_debug_config_default_seeds_known_area_colors() {
    let cfg = NavDebugConfig::default();
    // Walkable (0) and dimmed not-walkable (1) differ from the default
    // blue seed.
    assert_eq!(cfg.area_colors[1][0], 0.5);
    assert_eq!(cfg.area_colors[2][0], 1.0);
    assert_eq!(cfg.area_colors[3][1], 0.8);
    assert_eq!(cfg.area_colors[4][0], 1.0);
    assert_eq!(cfg.area_colors[5][2], 1.0);
}

#[test]
fn nav_debug_flags_bitwise_or_combines() {
    let flags = NavDebugFlags::WALKABLE_POLYGONS | NavDebugFlags::AGENT_PATHS;
    assert!(flags.contains(NavDebugFlags::WALKABLE_POLYGONS));
    assert!(flags.contains(NavDebugFlags::AGENT_PATHS));
    assert!(!flags.contains(NavDebugFlags::OFF_MESH_LINKS));
}

#[test]
fn nav_debug_flags_from_bits_truncate_round_trips() {
    let original = NavDebugFlags::WALKABLE_POLYGONS
        | NavDebugFlags::POLYGON_EDGES
        | NavDebugFlags::AGENT_VELOCITIES;
    let restored = NavDebugFlags::from_bits_truncate(original.bits());
    assert_eq!(original, restored);
}

#[test]
fn nav_debug_draw_buffer_clear_empties_all_lists() {
    let mut buf = NavDebugDrawBuffer::new();
    buf.triangles.push(DebugTri {
        a: Vec3::ZERO,
        b: Vec3::ONE,
        c: Vec3::splat(2.0),
        color: [0.0; 4],
    });
    buf.lines.push(DebugLine {
        a: Vec3::ZERO,
        b: Vec3::ONE,
        color: [0.0; 4],
    });
    buf.points.push(DebugPoint {
        p: Vec3::ZERO,
        radius: 1.0,
        color: [0.0; 4],
    });
    buf.arcs.push(DebugArc {
        start: Vec3::ZERO,
        end: Vec3::ONE,
        bidirectional: false,
        color: [0.0; 4],
    });
    assert!(!buf.is_empty());
    assert_eq!(buf.len(), 4);
    buf.clear();
    assert!(buf.is_empty());
    assert_eq!(buf.len(), 0);
}

#[test]
fn nav_debug_draw_buffer_default_is_empty() {
    let buf = NavDebugDrawBuffer::default();
    assert!(buf.is_empty());
}

#[test]
fn nav_mesh_stats_fields_round_trip() {
    let stats = NavMeshStats3D {
        vertex_count: 10,
        polygon_count: 4,
        off_mesh_link_count: 1,
        estimated_bytes: 1024,
        bounds_min: Vec3::new(-5.0, 0.0, -5.0),
        bounds_max: Vec3::new(5.0, 1.0, 5.0),
    };
    assert_eq!(stats.vertex_count, 10);
    assert_eq!(stats.polygon_count, 4);
    assert_eq!(stats.off_mesh_link_count, 1);
    assert_eq!(stats.estimated_bytes, 1024);
    assert_eq!(stats.bounds_min, Vec3::new(-5.0, 0.0, -5.0));
    assert_eq!(stats.bounds_max, Vec3::new(5.0, 1.0, 5.0));
}
