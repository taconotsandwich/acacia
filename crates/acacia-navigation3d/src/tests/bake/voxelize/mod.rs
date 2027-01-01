use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{Quaternion, Vector3};
use glam::Vec3;

fn quad_surface(corner: Vec3, size: Vec3, y: f32) -> BakeSurface {
    let v0 = Vec3::new(corner.x, y, corner.z);
    let v1 = Vec3::new(corner.x + size.x, y, corner.z);
    let v2 = Vec3::new(corner.x + size.x, y, corner.z + size.z);
    let v3 = Vec3::new(corner.x, y, corner.z + size.z);
    BakeSurface {
        vertices: vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        // Upward-facing winding in glam's right-handed coordinate system.
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

fn default_settings_with_cs(cs: f32, ch: f32) -> NavMeshBakeSettings3D {
    NavMeshBakeSettings3D {
        cell_size: cs,
        cell_height: ch,
        ..Default::default()
    }
}

#[test]
fn voxelize_single_quad_produces_expected_spans() {
    // 4x4 m quad at y=0, cs=1.0. Expect spans in every grid column.
    let surface = quad_surface(Vec3::ZERO, Vec3::new(4.0, 0.0, 4.0), 0.0);
    let agent = AgentType::default();
    let settings = default_settings_with_cs(1.0, 0.2);
    let (bmin, bmax) = compute_bounds(std::slice::from_ref(&surface)).unwrap();
    let (hf, chf) = voxelize(&[surface], &[], &agent, &settings, bmin, bmax);

    // Every column should have at least one span (the quad is exactly 4x4
    // and bounds are padded so each grid cell sees a fragment of the
    // triangle).
    let mut columns_with_span = 0;
    for col in &hf.spans {
        if !col.is_empty() {
            columns_with_span += 1;
        }
    }
    // We expect at least 16 columns to have spans (the 4x4 quad covers
    // exactly 16 unit cells; padding may grow that slightly).
    assert!(
        columns_with_span >= 16,
        "expected at least 16 columns with spans, got {columns_with_span}"
    );

    // Compact heightfield should also have walkable spans.
    assert!(!chf.spans.is_empty(), "compact heightfield is empty");
}

#[test]
fn voxelize_slope_marks_non_walkable_above_max_slope() {
    // 60-degree ramp: rises 1m over 1m in X. Slope = atan(1) = 45 degrees;
    // we need steeper than max_slope to fail. Use rise/run = sqrt(3) for
    // ~60 degrees.
    let dy = (3.0_f32).sqrt();
    let v0 = Vec3::new(0.0, 0.0, 0.0);
    let v1 = Vec3::new(1.0, dy, 0.0);
    let v2 = Vec3::new(1.0, dy, 1.0);
    let v3 = Vec3::new(0.0, 0.0, 1.0);
    let surface = BakeSurface {
        vertices: vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        // Upward-facing winding in glam's right-handed coordinate system;
        // the slope itself is steeper than max_slope so the spans should
        // still be rejected by the slope filter (not by the orientation
        // filter).
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    };
    let agent = AgentType {
        max_slope: std::f32::consts::FRAC_PI_4, // 45 degrees
        ..Default::default()
    };
    let settings = default_settings_with_cs(0.5, 0.2);
    let (bmin, bmax) = compute_bounds(std::slice::from_ref(&surface)).unwrap();
    let (hf, _chf) = voxelize(&[surface], &[], &agent, &settings, bmin, bmax);

    // No span should be walkable: every span came from a 60-degree
    // triangle.
    let any_walkable = hf.spans.iter().any(|col| col.iter().any(|s| s.walkable));
    assert!(!any_walkable, "expected no walkable spans above max_slope");
}

#[test]
fn voxelize_low_ceiling_blocks_clearance() {
    let agent_height = 2.0;
    let floor = quad_surface(Vec3::ZERO, Vec3::new(2.0, 0.0, 2.0), 0.0);
    // Ceiling 1.5m above floor; agent height 2.0m so clearance fails.
    let ceiling = quad_surface(Vec3::ZERO, Vec3::new(2.0, 0.0, 2.0), 1.5);
    let agent = AgentType {
        height: agent_height,
        ..Default::default()
    };
    let settings = default_settings_with_cs(0.5, 0.2);
    let (bmin, bmax) = compute_bounds(&[floor.clone(), ceiling.clone()]).unwrap();
    let (hf, _chf) = voxelize(&[floor, ceiling], &[], &agent, &settings, bmin, bmax);

    // The floor span (bottom of column) should be marked non-walkable.
    let mut found_blocked = false;
    for col in &hf.spans {
        if col.is_empty() {
            continue;
        }
        let bottom = &col[0];
        if !bottom.walkable {
            found_blocked = true;
            break;
        }
    }
    assert!(found_blocked, "expected ground span blocked by low ceiling");
}

#[test]
fn obstacle_carving_marks_spans_non_walkable() {
    // 4x4 floor quad with a 1x1 box obstacle in the center.
    let floor = quad_surface(Vec3::ZERO, Vec3::new(4.0, 0.0, 4.0), 0.0);
    let obstacle = BakeObstacle {
        shape: ObstacleShape3D::Box {
            half_extents: Vector3::new(0.5, 1.0, 0.5),
        },
        transform: (Vector3::new(2.0, 0.5, 2.0), Quaternion::IDENTITY),
    };
    let agent = AgentType::default();
    let settings = default_settings_with_cs(0.5, 0.2);
    let (bmin, bmax) = compute_bounds(std::slice::from_ref(&floor)).unwrap();
    let (hf, _chf) = voxelize(&[floor], &[obstacle], &agent, &settings, bmin, bmax);

    // The center column should have its span non-walkable.
    let cx = ((2.0 - bmin.x) / settings.cell_size) as i32;
    let cz = ((2.0 - bmin.z) / settings.cell_size) as i32;
    let col_idx = hf.col_index(cx, cz);
    let center_walkable = hf.spans[col_idx].iter().any(|s| s.walkable);
    assert!(!center_walkable, "expected center column to be carved by obstacle");
}

#[test]
fn a_ramp_fills_each_column_with_only_its_own_height_range() {
    // One row of four 1 m columns. The ramp rises 0.5 m per metre along x,
    // so column x holds heights 0.5 * x to 0.5 * (x + 1).
    let mut hf = Heightfield {
        width: 4,
        height: 1,
        bmin: Vec3::ZERO,
        bmax: Vec3::new(4.0, 4.0, 1.0),
        cs: 1.0,
        ch: 0.35,
        spans: vec![Vec::new(); 4],
    };

    rasterize_triangle(
        &mut hf,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 2.0, 0.0),
        Vec3::new(4.0, 2.0, 1.0),
        AREA_WALKABLE,
        true,
    );

    // In 0.35 m cells the bottom rounds down and the top rounds up.
    let spans: Vec<Vec<(u16, u16)>> = hf
        .spans
        .iter()
        .map(|column| column.iter().map(|span| (span.smin, span.smax)).collect())
        .collect();
    assert_eq!(spans, vec![vec![(0, 2)], vec![(1, 3)], vec![(2, 5)], vec![(4, 6)]]);
}

#[test]
fn a_triangle_over_several_rows_fills_only_the_columns_it_covers() {
    // Three rows of four 1 m columns. The triangle's edge runs from x = 4 at
    // z = 0 to x = 0 at z = 3, and its height equals z.
    let mut hf = Heightfield {
        width: 4,
        height: 3,
        bmin: Vec3::ZERO,
        bmax: Vec3::new(4.0, 4.0, 3.0),
        cs: 1.0,
        ch: 0.35,
        spans: vec![Vec::new(); 12],
    };

    rasterize_triangle(
        &mut hf,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(0.0, 3.0, 3.0),
        AREA_WALKABLE,
        true,
    );

    let spans: Vec<Vec<(u16, u16)>> = hf
        .spans
        .iter()
        .map(|column| column.iter().map(|span| (span.smin, span.smax)).collect())
        .collect();
    assert_eq!(
        spans,
        vec![
            vec![(0, 3)],
            vec![(0, 3)],
            vec![(0, 3)],
            vec![(0, 3)],
            vec![(2, 6)],
            vec![(2, 6)],
            vec![(2, 5)],
            vec![],
            vec![(5, 9)],
            vec![(5, 7)],
            vec![],
            vec![],
        ]
    );
}
