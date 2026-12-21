use acacia_gizmos::GizmoRenderFrame;
use acacia_navigation::debug::{DebugLine, DebugTri};

use super::*;

#[test]
fn adapter_submits_every_navigation_primitive() {
    let mut debug = NavDebugDrawBuffer::new();
    debug.triangles.push(DebugTri {
        a: Vec3::ZERO,
        b: Vec3::X,
        c: Vec3::Z,
        color: [0.2, 0.4, 1.0, 0.5],
    });
    debug.lines.push(DebugLine {
        a: Vec3::ZERO,
        b: Vec3::ONE,
        color: [1.0; 4],
    });
    debug.points.push(DebugPoint {
        p: Vec3::ZERO,
        radius: 0.25,
        color: [1.0, 0.0, 1.0, 1.0],
    });
    debug.arcs.push(DebugArc {
        start: Vec3::ZERO,
        end: Vec3::new(2.0, 0.0, 0.0),
        bidirectional: true,
        color: [1.0, 0.6, 0.2, 0.9],
    });

    let mut gizmos = Gizmos3D::new();
    append_navigation_debug(&debug, &ViewportPalette::from_theme(), &mut gizmos);

    let mut frame = GizmoRenderFrame::default();
    acacia_gizmos::engine::collect_gizmos_3d(&gizmos, &Default::default(), &mut frame.batch_3d);
    assert_eq!(frame.batch_3d.triangles.len(), 1);
    assert_eq!(frame.batch_3d.segments.len(), 24);
    assert_eq!(frame.batch_3d.triangles[0].p0[1], SURFACE_LIFT);
    assert_eq!(
        frame.batch_3d.triangles[0].color,
        Color::new(0.2, 0.4, 1.0, 0.5).to_linear().to_array()
    );
}

#[test]
fn zero_sized_markers_and_degenerate_arcs_emit_nothing() {
    let mut debug = NavDebugDrawBuffer::new();
    debug.points.push(DebugPoint {
        p: Vec3::ZERO,
        radius: 0.0,
        color: [1.0; 4],
    });
    debug.arcs.push(DebugArc {
        start: Vec3::ONE,
        end: Vec3::ONE,
        bidirectional: true,
        color: [1.0; 4],
    });

    let mut gizmos = Gizmos3D::new();
    append_navigation_debug(&debug, &ViewportPalette::from_theme(), &mut gizmos);

    let mut frame = GizmoRenderFrame::default();
    acacia_gizmos::engine::collect_gizmos_3d(&gizmos, &Default::default(), &mut frame.batch_3d);
    assert!(frame.batch_3d.is_empty());
}

#[test]
fn semantic_navigation_lines_take_palette_colors_and_others_keep_theirs() {
    let palette = ViewportPalette::from_theme();
    let area = [0.2, 0.4, 1.0, 0.5];
    let mut debug = NavDebugDrawBuffer::new();
    for color in [
        COLOR_EDGE,
        COLOR_AGENT_PATH,
        COLOR_AGENT_VELOCITY,
        COLOR_OBSTACLE_CARVE,
        area,
    ] {
        debug.lines.push(DebugLine {
            a: Vec3::ZERO,
            b: Vec3::X,
            color,
        });
    }

    let mut gizmos = Gizmos3D::new();
    append_navigation_debug(&debug, &palette, &mut gizmos);
    let mut frame = GizmoRenderFrame::default();
    acacia_gizmos::engine::collect_gizmos_3d(&gizmos, &Default::default(), &mut frame.batch_3d);

    let drawn = |token, alpha: f32| {
        let [red, green, blue, _] = rgba_f32(token);
        Color::new(red, green, blue, alpha).to_linear().to_array()
    };
    let expected = [
        drawn(palette.text_2, COLOR_EDGE[3]),
        drawn(palette.accent, COLOR_AGENT_PATH[3]),
        drawn(palette.info, COLOR_AGENT_VELOCITY[3]),
        drawn(palette.danger, COLOR_OBSTACLE_CARVE[3]),
        Color::new(0.2, 0.4, 1.0, 0.5).to_linear().to_array(),
    ];
    let actual: Vec<[f32; 4]> = frame.batch_3d.segments.iter().map(|segment| segment.color).collect();
    assert_eq!(actual, expected);
}
