use super::*;
use crate::MeshVertexAttributes;
use acacia_core::{Aabb3D, Vector3};

fn dummy_mesh() -> Mesh {
    Mesh {
        positions: vec![[0.0; 3]],
        normals: vec![],
        uvs: vec![],
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::ONE),
        vertex_format: MeshVertexAttributes::Position,
        lods: Vec::new(),
    }
}

/// Build an N x N tessellated plane in the XZ plane producing a dense,
/// well-connected indexed triangle mesh suitable for simplification.
fn grid_mesh(n: usize) -> Mesh {
    let mut positions = Vec::with_capacity((n + 1) * (n + 1));
    let mut normals = Vec::with_capacity((n + 1) * (n + 1));
    let mut uvs = Vec::with_capacity((n + 1) * (n + 1));
    for z in 0..=n {
        for x in 0..=n {
            let fx = x as f32 / n as f32;
            let fz = z as f32 / n as f32;
            positions.push([fx, 0.0, fz]);
            normals.push([0.0, 1.0, 0.0]);
            uvs.push([fx, fz]);
        }
    }
    let stride = n + 1;
    let mut indices = Vec::with_capacity(n * n * 6);
    for z in 0..n {
        for x in 0..n {
            let i0 = (z * stride + x) as u32;
            let i1 = (z * stride + x + 1) as u32;
            let i2 = ((z + 1) * stride + x) as u32;
            let i3 = ((z + 1) * stride + x + 1) as u32;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }
    Mesh {
        positions,
        normals,
        uvs,
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices,
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 1.0)),
        vertex_format: MeshVertexAttributes::PositionNormalUV,
        lods: Vec::new(),
    }
}

#[test]
fn generate_lods_produces_decreasing_levels() {
    let base = grid_mesh(16); // 512 triangles
    let group = generate_lods(&base, &LodGenConfig::default()).unwrap();

    assert!(!group.levels.is_empty(), "expected at least one generated LOD level");

    let base_tris = base.indices.len() / 3;
    let mut prev_tris = base_tris;
    for (i, level) in group.levels.iter().enumerate() {
        let tris = level.mesh.indices.len() / 3;
        assert!(tris > 0, "level {i} must have triangles");
        assert!(
            tris < prev_tris,
            "level {i} triangle count {tris} must be < previous {prev_tris}"
        );
        prev_tris = tris;

        let vert_count = level.mesh.positions.len() as u32;
        assert!(vert_count > 0, "level {i} must have vertices");
        for &idx in &level.mesh.indices {
            assert!(
                idx < vert_count,
                "level {i} index {idx} out of range ({vert_count} verts)"
            );
        }
        for p in &level.mesh.positions {
            for c in p {
                assert!(c.is_finite(), "level {i} has non-finite position component");
            }
        }
        assert!(level.mesh.lods.is_empty(), "LOD levels must not nest further LODs");
    }
}

#[test]
fn generate_lods_maps_each_level_vertex_to_the_base_vertex_it_copies() {
    let mut base = grid_mesh(16);
    base.tangents = (0..base.positions.len()).map(|i| [i as f32, 0.0, 0.0, 1.0]).collect();
    let group = generate_lods(&base, &LodGenConfig::default()).unwrap();
    assert!(!group.levels.is_empty());

    for (i, level) in group.levels.iter().enumerate() {
        assert_eq!(
            level.source_vertices.len(),
            level.mesh.positions.len(),
            "level {i} maps every vertex"
        );
        for (vertex, &source) in level.source_vertices.iter().enumerate() {
            let source = source as usize;
            assert!(
                source < base.positions.len(),
                "level {i} source {source} is a base vertex"
            );
            assert_eq!(level.mesh.positions[vertex], base.positions[source]);
            assert_eq!(level.mesh.normals[vertex], base.normals[source]);
            assert_eq!(level.mesh.uvs[vertex], base.uvs[source]);
            assert_eq!(level.mesh.tangents[vertex], base.tangents[source]);
        }
        let mut sources = level.source_vertices.clone();
        sources.sort_unstable();
        sources.dedup();
        assert_eq!(
            sources.len(),
            level.source_vertices.len(),
            "level {i} copies each base vertex once"
        );
    }
}

#[test]
fn generate_lods_handles_non_indexed_mesh() {
    let mut base = grid_mesh(8);
    base.indices.clear();
    let group = generate_lods(&base, &LodGenConfig::default()).unwrap();
    assert!(group.levels.is_empty());
}

#[test]
fn generate_lods_leaves_a_mesh_with_non_finite_positions_at_full_detail() {
    for value in [f32::NAN, f32::INFINITY] {
        let mut base = grid_mesh(16);
        base.positions[40][1] = value;
        let group = generate_lods(&base, &LodGenConfig::default()).unwrap();
        assert!(group.levels.is_empty(), "{value}");
    }
}

#[test]
fn generate_lods_leaves_a_mesh_with_an_index_past_its_vertices_at_full_detail() {
    let mut base = grid_mesh(16);
    base.indices[7] = base.positions.len() as u32;
    let group = generate_lods(&base, &LodGenConfig::default()).unwrap();
    assert!(group.levels.is_empty());
}

#[test]
fn generate_lods_disabled_returns_empty() {
    let base = grid_mesh(8);
    let cfg = LodGenConfig {
        enabled: false,
        ..LodGenConfig::default()
    };
    let group = generate_lods(&base, &cfg).unwrap();
    assert!(group.levels.is_empty());
}

#[test]
fn generate_lods_tiny_mesh_yields_no_degenerate_levels() {
    // A single triangle cannot be simplified to a smaller non-empty mesh.
    let base = dummy_triangle();
    let group = generate_lods(&base, &LodGenConfig::default()).unwrap();
    for level in &group.levels {
        assert!(level.mesh.indices.len() >= 3);
        assert_eq!(level.mesh.indices.len() % 3, 0);
    }
}

#[test]
fn generate_lods_rejects_mismatched_thresholds() {
    let base = grid_mesh(8);
    let cfg = LodGenConfig {
        screen_thresholds: vec![0.4],
        ..LodGenConfig::default()
    };

    assert!(generate_lods(&base, &cfg).is_err());
}

#[test]
fn generate_lods_rejects_invalid_ordering() {
    let base = grid_mesh(8);
    let cfg = LodGenConfig {
        target_ratios: vec![0.25, 0.5],
        ..LodGenConfig::default()
    };

    assert!(generate_lods(&base, &cfg).is_err());
}

fn dummy_triangle() -> Mesh {
    Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 1.0)),
        vertex_format: MeshVertexAttributes::Position,
        lods: Vec::new(),
    }
}

fn make_group() -> LodGroup {
    LodGroup::new(vec![
        LodLevel {
            mesh: dummy_mesh(),
            screen_threshold: 0.5,
            source_vertices: Vec::new(),
        },
        LodLevel {
            mesh: dummy_mesh(),
            screen_threshold: 0.25,
            source_vertices: Vec::new(),
        },
        LodLevel {
            mesh: dummy_mesh(),
            screen_threshold: 0.0,
            source_vertices: Vec::new(),
        },
    ])
}

#[test]
fn select_highest_detail_when_large() {
    let group = make_group();
    // Coverage above highest threshold -> LOD 0
    assert_eq!(group.select(0.8), 0);
    assert_eq!(group.select(0.5), 0);
}

#[test]
fn select_middle_lod() {
    let group = make_group();
    // Coverage below 0.5 but above 0.25 -> LOD 1
    assert_eq!(group.select(0.4), 1);
    assert_eq!(group.select(0.25), 1);
}

#[test]
fn select_lowest_lod_when_small() {
    let group = make_group();
    // Coverage below 0.25 -> LOD 2
    assert_eq!(group.select(0.1), 2);
    assert_eq!(group.select(0.0), 2);
}

#[test]
fn select_single_level() {
    let group = LodGroup::new(vec![LodLevel {
        mesh: dummy_mesh(),
        screen_threshold: 0.5,
        source_vertices: Vec::new(),
    }]);
    // Single level always returns 0
    assert_eq!(group.select(1.0), 0);
    assert_eq!(group.select(0.0), 0);
}

#[test]
fn select_empty_group() {
    let group = LodGroup::new(vec![]);
    // Empty group returns 0 (saturating_sub)
    assert_eq!(group.select(0.5), 0);
}

#[test]
fn select_boundary_values() {
    let group = make_group();
    // Exactly at threshold values
    assert_eq!(group.select(0.5), 0);
    assert_eq!(group.select(0.25), 1);
    assert_eq!(group.select(0.0), 2);
}

#[test]
fn select_decreasing_coverage_gives_increasing_lod() {
    let group = make_group();
    let coverages = [1.0, 0.6, 0.5, 0.3, 0.25, 0.1, 0.0];
    let mut prev_lod = 0;
    for &c in &coverages {
        let lod = group.select(c);
        assert!(
            lod >= prev_lod,
            "LOD should be non-decreasing as coverage decreases: coverage={c}, lod={lod}, prev={prev_lod}"
        );
        prev_lod = lod;
    }
}

#[test]
fn generate_lods_rejects_an_incomplete_triangle_list_before_simplifying() {
    let mut base = grid_mesh(2);
    base.indices.pop();
    assert!(
        generate_lods(&base, &LodGenConfig::default())
            .unwrap()
            .levels
            .is_empty()
    );
}

#[test]
fn generate_lods_keeps_a_valid_single_triangle_level() {
    let mut base = dummy_triangle();
    base.positions = vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.5, 0.0, 0.5]];
    base.indices = vec![0, 2, 3, 2, 1, 3, 1, 0, 3];
    base.bounds = crate::bounds_from_positions(&base.positions);
    let config = LodGenConfig {
        target_ratios: vec![0.34],
        screen_thresholds: vec![0.25],
        ..Default::default()
    };

    let group = generate_lods(&base, &config).unwrap();

    assert_eq!(group.levels.len(), 1);
    let level = &group.levels[0];
    assert_eq!(level.mesh.indices.len(), 3);
    assert_eq!(level.mesh.positions.len(), 3);
    assert_eq!(level.screen_threshold, 0.25);
    assert_eq!(level.mesh.bounds, base.bounds);
    let mut sources = level.source_vertices.clone();
    sources.sort_unstable();
    assert_eq!(sources, [0, 1, 2]);
}
