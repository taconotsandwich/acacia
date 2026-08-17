use super::*;
use crate::data::HeightmapFormat;
use acacia_core::AssetId;
use acacia_loader::Handle;

// -----------------------------------------------------------------
// Test fixtures
// -----------------------------------------------------------------

/// `GizmoSink` impl that captures every emitted segment so tests
/// can inspect tessellation count, vertex positions, and colours
/// without spinning up a render-graph.
#[derive(Default)]
struct CaptureSink {
    segments: Vec<(Vec3, Vec3, [f32; 4])>,
}

impl GizmoSink for CaptureSink {
    fn line(&mut self, p0: Vec3, p1: Vec3, color: [f32; 4]) {
        self.segments.push((p0, p1, color));
    }
}

/// Build a minimal `TerrainData` with a flat height range so
/// heightmap sampling returns a deterministic value.
fn make_terrain_data(height: f32) -> TerrainData {
    TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (height, height),
        heightmap_resolution: 5,
        splatmap_resolution: 5,
        layers: Vec::new(),
        heightmap_format: HeightmapFormat::R16Unorm,
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: 0xFFFF_FFFF,
        collision_groups_filter: 0xFFFF_FFFF,
        tile_path_prefix: String::new(),
    }
}

fn make_terrain(terrain_data_handle: Handle<TerrainData>) -> Terrain3D {
    Terrain3D {
        terrain_data: terrain_data_handle,
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        world_origin_xz: Vec2::ZERO,
        streaming_config: crate::components::StreamingConfig::default(),
        clipmap_levels: 6,
        clipmap_base_resolution: 64,
        collision_resolution: 0,
    }
}

/// Build a `resolution x resolution` R16Unorm heightmap where
/// every texel encodes a value that — once mapped through
/// `height_range = (lo, hi)` — produces a Y that varies linearly
/// with X (so we can validate the projected ring tracks a tilted
/// surface).
fn ramped_heightmap_r16(resolution: u32) -> Vec<u8> {
    let count = (resolution * resolution) as usize;
    let mut out = Vec::with_capacity(count * 2);
    for y in 0..resolution {
        for x in 0..resolution {
            // Vary the encoded value with X so the bilinear sample
            // produces a +X-ascending ramp inside the tile.
            let _ = y;
            let t = x as f32 / (resolution - 1).max(1) as f32;
            let encoded = (t * u16::MAX as f32) as u16;
            out.extend_from_slice(&encoded.to_le_bytes());
        }
    }
    out
}

// -----------------------------------------------------------------
// Tests
// -----------------------------------------------------------------

#[test]
fn gizmo_tessellates_circle() {
    // Flat terrain at y=0 so we only validate XZ tessellation.
    let terrain_data = make_terrain_data(0.0);
    let handle = Handle::<TerrainData>::new(AssetId::new());
    let terrain = make_terrain(handle);

    let gizmo = BrushGizmo {
        position: Vec2::new(10.0, 10.0),
        radius: 5.0,
        falloff: BrushFalloff::Smooth,
        inner_radius: None,
    };

    let mut sink = CaptureSink::default();
    gizmo.draw(
        &terrain,
        &terrain_data,
        &mut sink,
        [1.0, 1.0, 1.0, 1.0],
        |_| None,
    );

    // RING_SEGMENTS outer-ring segments + 1 centre tick (no inner
    // ring because `inner_radius == None`).
    assert_eq!(sink.segments.len(), RING_SEGMENTS as usize + 1);

    // Every ring segment endpoint (i.e. not the centre tick, the
    // final one) sits ~radius from the brush centre on the XZ
    // plane. The centre tick is the LAST emitted segment per
    // `BrushGizmo::draw`.
    let ring = &sink.segments[..RING_SEGMENTS as usize];
    let centre = Vec2::new(gizmo.position.x, gizmo.position.y);
    for (i, (p0, p1, _)) in ring.iter().enumerate() {
        let d0 = (Vec2::new(p0.x, p0.z) - centre).length();
        let d1 = (Vec2::new(p1.x, p1.z) - centre).length();
        assert!(
            (d0 - gizmo.radius).abs() < 1e-3,
            "ring segment {i} start at radius {d0}, expected {}",
            gizmo.radius
        );
        assert!(
            (d1 - gizmo.radius).abs() < 1e-3,
            "ring segment {i} end at radius {d1}, expected {}",
            gizmo.radius
        );
    }

    // The centre tick: starts at centre XZ, goes straight up.
    let (base, tip, _) = sink.segments[RING_SEGMENTS as usize];
    assert!((base.x - gizmo.position.x).abs() < 1e-6);
    assert!((base.z - gizmo.position.y).abs() < 1e-6);
    assert!((tip.x - gizmo.position.x).abs() < 1e-6);
    assert!((tip.z - gizmo.position.y).abs() < 1e-6);
    assert!(tip.y > base.y, "centre tick should point in +Y");
}

#[test]
fn gizmo_emits_inner_ring_when_radius_set() {
    let terrain_data = make_terrain_data(0.0);
    let handle = Handle::<TerrainData>::new(AssetId::new());
    let terrain = make_terrain(handle);

    let gizmo = BrushGizmo {
        position: Vec2::ZERO,
        radius: 10.0,
        falloff: BrushFalloff::Smooth,
        inner_radius: Some(4.0),
    };

    let mut sink = CaptureSink::default();
    gizmo.draw(
        &terrain,
        &terrain_data,
        &mut sink,
        [1.0, 1.0, 1.0, 1.0],
        |_| None,
    );

    // Outer ring (N) + inner ring (N) + centre tick (1).
    assert_eq!(sink.segments.len(), (RING_SEGMENTS as usize) * 2 + 1);

    // Inner ring segments come SECOND in submission order; check
    // they sit at the inner radius.
    let inner_start = RING_SEGMENTS as usize;
    let inner_end = inner_start + RING_SEGMENTS as usize;
    for (p0, p1, color) in &sink.segments[inner_start..inner_end] {
        let d0 = Vec2::new(p0.x, p0.z).length();
        let d1 = Vec2::new(p1.x, p1.z).length();
        assert!((d0 - 4.0).abs() < 1e-3);
        assert!((d1 - 4.0).abs() < 1e-3);
        // Inner ring drawn at half alpha to read as "fainter".
        assert!((color[3] - 0.5).abs() < 1e-6, "expected half alpha");
    }
}

#[test]
fn gizmo_projects_onto_terrain() {
    // Tile with a +X ramp from y=0 to y=10. The ring centre sits
    // at (32, 32) (mid-tile), so endpoints to the east should
    // sample a higher Y than endpoints to the west.
    let resolution = 5;
    let heightmap = ramped_heightmap_r16(resolution);
    let mut terrain_data = make_terrain_data(0.0);
    terrain_data.height_range = (0.0, 10.0);
    terrain_data.heightmap_resolution = resolution;
    let handle = Handle::<TerrainData>::new(AssetId::new());
    let terrain = make_terrain(handle);

    let gizmo = BrushGizmo {
        position: Vec2::new(32.0, 32.0),
        radius: 16.0,
        falloff: BrushFalloff::Smooth,
        inner_radius: None,
    };

    let mut sink = CaptureSink::default();
    gizmo.draw(
        &terrain,
        &terrain_data,
        &mut sink,
        [1.0, 1.0, 1.0, 1.0],
        |_coord| {
            Some(TileSampleData {
                heightmap: &heightmap,
                format: HeightmapFormat::R16Unorm,
                hole_mask: None,
                resolution,
            })
        },
    );

    // Walk the ring, find the +X-most and -X-most vertices and
    // confirm the +X vertex sits visibly higher (the ramp goes up
    // with X). The exact Y depends on the bilinear sample but the
    // east endpoint must exceed the west endpoint by something
    // comparable to the ramp's slope across the ring's diameter.
    let ring = &sink.segments[..RING_SEGMENTS as usize];
    let east = ring
        .iter()
        .map(|(p, _, _)| *p)
        .max_by(|a, b| a.x.partial_cmp(&b.x).unwrap())
        .unwrap();
    let west = ring
        .iter()
        .map(|(p, _, _)| *p)
        .min_by(|a, b| a.x.partial_cmp(&b.x).unwrap())
        .unwrap();
    assert!(
        east.y > west.y + 1.0,
        "east={east:?} west={west:?}: expected the +X side to drape higher"
    );

    // Every emitted ring vertex Y must be in `[height_range.0,
    // height_range.1] + RING_LIFT_Y` — the gizmo never reads back
    // a hole sentinel on this all-solid tile.
    for (p0, p1, _) in ring {
        for p in [p0, p1] {
            assert!(
                p.y >= 0.0 + RING_LIFT_Y - 1e-3 && p.y <= 10.0 + RING_LIFT_Y + 1e-3,
                "ring vertex Y {y} outside lifted height range",
                y = p.y
            );
        }
    }
}

#[test]
fn gizmo_handles_zero_radius() {
    // Degenerate radius -> no draw calls and no crash. The
    // editor's slider can scrub through zero during a stroke
    // and we don't want a panic in that path.
    let terrain_data = make_terrain_data(0.0);
    let handle = Handle::<TerrainData>::new(AssetId::new());
    let terrain = make_terrain(handle);

    let gizmo = BrushGizmo {
        position: Vec2::ZERO,
        radius: 0.0,
        falloff: BrushFalloff::Smooth,
        inner_radius: None,
    };

    let mut sink = CaptureSink::default();
    gizmo.draw(
        &terrain,
        &terrain_data,
        &mut sink,
        [1.0, 1.0, 1.0, 1.0],
        |_| None,
    );

    assert!(sink.segments.is_empty(), "zero-radius gizmo emits nothing");

    // Negative and NaN radius also go through the same guard.
    for bad in [-1.0, f32::NAN, f32::INFINITY] {
        let g = BrushGizmo {
            radius: bad,
            ..gizmo.clone()
        };
        let mut s = CaptureSink::default();
        g.draw(&terrain, &terrain_data, &mut s, [1.0; 4], |_| None);
        assert!(
            s.segments.is_empty(),
            "non-positive/non-finite radius {bad} must emit no segments"
        );
    }
}

#[test]
fn gizmo_falls_back_to_centre_y_on_missing_tile() {
    // `tile_lookup` returns None for every coord => every height
    // sample lands on `HOLE_SENTINEL_HEIGHT`. The gizmo must
    // substitute the brush centre's Y (also a sentinel here,
    // which we resolve to `0.0` per the same fallback) rather
    // than emit ring vertices at `f32::MIN`.
    let terrain_data = make_terrain_data(0.0);
    let handle = Handle::<TerrainData>::new(AssetId::new());
    let terrain = make_terrain(handle);

    let gizmo = BrushGizmo {
        position: Vec2::new(10.0, 10.0),
        radius: 5.0,
        falloff: BrushFalloff::Smooth,
        inner_radius: None,
    };

    let mut sink = CaptureSink::default();
    gizmo.draw(
        &terrain,
        &terrain_data,
        &mut sink,
        [1.0, 1.0, 1.0, 1.0],
        |_| None,
    );

    for (p0, p1, _) in &sink.segments {
        assert!(
            p0.y.is_finite() && p0.y > HOLE_SENTINEL_HEIGHT / 2.0,
            "p0.y={} fell through the hole-sentinel fallback",
            p0.y
        );
        assert!(
            p1.y.is_finite() && p1.y > HOLE_SENTINEL_HEIGHT / 2.0,
            "p1.y={} fell through the hole-sentinel fallback",
            p1.y
        );
    }
}

#[test]
fn gizmo_drops_invalid_inner_radius() {
    let terrain_data = make_terrain_data(0.0);
    let handle = Handle::<TerrainData>::new(AssetId::new());
    let terrain = make_terrain(handle);

    // Inner radius >= outer radius is invalid; the inner ring is
    // suppressed (so we still get the outer ring + centre tick).
    let gizmo = BrushGizmo {
        position: Vec2::ZERO,
        radius: 5.0,
        falloff: BrushFalloff::Smooth,
        inner_radius: Some(5.0),
    };
    let mut sink = CaptureSink::default();
    gizmo.draw(&terrain, &terrain_data, &mut sink, [1.0; 4], |_| None);
    assert_eq!(sink.segments.len(), RING_SEGMENTS as usize + 1);

    // NaN / negative inner radius is also dropped.
    for bad in [-1.0, f32::NAN] {
        let g = BrushGizmo {
            inner_radius: Some(bad),
            ..gizmo.clone()
        };
        let mut s = CaptureSink::default();
        g.draw(&terrain, &terrain_data, &mut s, [1.0; 4], |_| None);
        assert_eq!(s.segments.len(), RING_SEGMENTS as usize + 1);
    }
}

#[cfg(feature = "runtime-render")]
#[test]
fn gizmo_emits_into_immediate_draw_queue() {
    // Sanity-check that the `GizmoSink for ImmediateDrawQueue`
    // impl is wired so production code can pass an actual queue
    // without an adapter.
    let terrain_data = make_terrain_data(0.0);
    let handle = Handle::<TerrainData>::new(AssetId::new());
    let terrain = make_terrain(handle);

    let gizmo = BrushGizmo {
        position: Vec2::ZERO,
        radius: 3.0,
        falloff: BrushFalloff::Smooth,
        inner_radius: None,
    };

    let mut queue = acacia_render::ImmediateDrawQueue::new();
    gizmo.draw(&terrain, &terrain_data, &mut queue, [1.0; 4], |_| None);

    // 64 outer-ring segments + 1 centre tick = 65 lines = 130
    // vertices.
    assert_eq!(queue.line_count(), RING_SEGMENTS as usize + 1);
    assert_eq!(queue.vertex_count(), (RING_SEGMENTS as usize + 1) * 2);
}
