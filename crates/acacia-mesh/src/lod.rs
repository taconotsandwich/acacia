use serde::{Deserialize, Serialize};

#[cfg(not(target_arch = "wasm32"))]
use crate::BoundingBox;
use crate::Mesh;

/// A single LOD level with its mesh and the screen coverage threshold
/// at which to switch to a coarser level.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LodLevel {
    /// The mesh for this LOD level. Its own `lods` field is always empty.
    pub mesh: Mesh,
    /// Screen coverage threshold (0.0-1.0). When the projected screen size
    /// falls below this threshold, the next coarser LOD is used.
    pub screen_threshold: f32,
}

/// A group of LOD levels for a single renderable object.
/// Levels are ordered from highest detail (index 0) to lowest.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LodGroup {
    pub levels: Vec<LodLevel>,
}

/// Configuration for automatic LOD generation at import time.
#[derive(Clone, Debug, PartialEq)]
pub struct LodGenConfig {
    /// When false, `generate_lods` returns an empty group.
    pub enabled: bool,
    /// Target triangle ratios relative to the base mesh, applied in order.
    /// Each value should be in (0.0, 1.0); typically monotonically decreasing.
    pub target_ratios: Vec<f32>,
    /// Target geometric error passed to the simplifier (relative units).
    pub target_error: f32,
    /// Screen coverage thresholds assigned to generated levels, highest first.
    pub screen_thresholds: Vec<f32>,
}

impl Default for LodGenConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            target_ratios: vec![0.5, 0.25],
            target_error: 0.02,
            screen_thresholds: vec![0.4, 0.15],
        }
    }
}

/// Generate decimated LOD levels for `base` using meshopt's simplifier.
///
/// Returns a [`LodGroup`] whose levels are ordered highest detail first. The
/// base mesh itself is NOT included as a level; only the coarser, generated
/// levels are returned.
///
/// Guarantees about the returned levels:
/// - Triangle counts are strictly decreasing across the returned sequence.
/// - Every returned level has more than zero triangles and only in-range
///   indices.
/// - Each level's mesh is self-contained (its indices reference only the
///   vertices copied into that level) and its own `lods` field is empty.
///
/// A mesh that is non-indexed, empty, or too small to simplify yields an empty
/// group. Any target ratio that fails to produce a strictly smaller, non-empty
/// level is skipped.
#[cfg(not(target_arch = "wasm32"))]
pub fn generate_lods(base: &Mesh, cfg: &LodGenConfig) -> LodGroup {
    if !cfg.enabled {
        return LodGroup::new(Vec::new());
    }

    // Only indexed triangle meshes can be simplified.
    let base_triangles = base.indices.len() / 3;
    if base.indices.is_empty() || !base.indices.len().is_multiple_of(3) || base_triangles == 0 {
        return LodGroup::new(Vec::new());
    }

    // meshopt reads positions through a byte adapter with a 12-byte stride.
    let position_bytes: &[u8] = bytemuck::cast_slice(&base.positions);
    let adapter = match meshopt::VertexDataAdapter::new(position_bytes, 12, 0) {
        Ok(adapter) => adapter,
        Err(_) => return LodGroup::new(Vec::new()),
    };

    let mut levels: Vec<LodLevel> = Vec::new();
    // Tracks the smallest index count emitted so far so each new level is
    // strictly coarser than the previous one.
    let mut prev_index_count = base.indices.len();

    for (level_idx, ratio) in cfg.target_ratios.iter().enumerate() {
        if !ratio.is_finite() || *ratio <= 0.0 || *ratio >= 1.0 {
            continue;
        }

        let target_index_count = ((base.indices.len() as f32) * ratio).round() as usize;
        // Round down to a whole number of triangles; require at least one.
        let target_index_count = (target_index_count / 3) * 3;
        if target_index_count < 3 {
            continue;
        }

        let simplified = meshopt::simplify(
            &base.indices,
            &adapter,
            target_index_count,
            cfg.target_error,
            meshopt::SimplifyOptions::None,
            None,
        );

        // Skip levels that are degenerate or not strictly coarser than the
        // previous emitted level (this also drops duplicate results).
        if simplified.len() < 3
            || !simplified.len().is_multiple_of(3)
            || simplified.len() >= prev_index_count
        {
            continue;
        }

        let level_mesh = compact_mesh(base, &simplified);
        // A compacted level must still hold real geometry.
        if level_mesh.indices.len() < 3 || level_mesh.positions.is_empty() {
            continue;
        }

        prev_index_count = level_mesh.indices.len();
        let screen_threshold = threshold_for_level(cfg, level_idx, levels.len());
        levels.push(LodLevel {
            mesh: level_mesh,
            screen_threshold,
        });
    }

    LodGroup::new(levels)
}

#[cfg(target_arch = "wasm32")]
pub fn generate_lods(_base: &Mesh, cfg: &LodGenConfig) -> LodGroup {
    if cfg.enabled {
        panic!("automatic mesh LOD generation is not supported by the web runtime");
    }
    LodGroup::new(Vec::new())
}

/// Pick a screen threshold for a generated level. Prefers the configured
/// threshold at `config_index`, falling back to the value for the emitted
/// position, then to a small positive default.
#[cfg(not(target_arch = "wasm32"))]
fn threshold_for_level(cfg: &LodGenConfig, config_index: usize, emitted_index: usize) -> f32 {
    cfg.screen_thresholds
        .get(config_index)
        .or_else(|| cfg.screen_thresholds.get(emitted_index))
        .or_else(|| cfg.screen_thresholds.last())
        .copied()
        .unwrap_or(0.01)
}

/// Build a self-contained mesh from `base` that references only the vertices
/// used by `indices`, remapping indices to a compact 0-based range and copying
/// across every non-empty attribute array in vertex order.
#[cfg(not(target_arch = "wasm32"))]
fn compact_mesh(base: &Mesh, indices: &[u32]) -> Mesh {
    // Map each original vertex index to its position in the compacted arrays,
    // preserving first-use order so attribute correspondence is maintained.
    let mut remap: Vec<Option<u32>> = vec![None; base.positions.len()];
    let mut kept: Vec<usize> = Vec::new();
    let mut new_indices: Vec<u32> = Vec::with_capacity(indices.len());

    for &old in indices {
        let old = old as usize;
        // Guard against any out-of-range index from the simplifier.
        if old >= base.positions.len() {
            continue;
        }
        let new = match remap[old] {
            Some(new) => new,
            None => {
                let new = kept.len() as u32;
                remap[old] = Some(new);
                kept.push(old);
                new
            }
        };
        new_indices.push(new);
    }

    let take_3 = |src: &[[f32; 3]]| -> Vec<[f32; 3]> {
        if src.is_empty() {
            Vec::new()
        } else {
            kept.iter().map(|&i| src[i]).collect()
        }
    };
    let take_2 = |src: &[[f32; 2]]| -> Vec<[f32; 2]> {
        if src.is_empty() {
            Vec::new()
        } else {
            kept.iter().map(|&i| src[i]).collect()
        }
    };
    let take_4 = |src: &[[f32; 4]]| -> Vec<[f32; 4]> {
        if src.is_empty() {
            Vec::new()
        } else {
            kept.iter().map(|&i| src[i]).collect()
        }
    };

    let positions = take_3(&base.positions);
    let normals = take_3(&base.normals);
    let uvs = take_2(&base.uvs);
    let uv_sets: Vec<Vec<[f32; 2]>> = base.uv_sets.iter().map(|set| take_2(set)).collect();
    let colors = take_4(&base.colors);
    let tangents = take_4(&base.tangents);
    let bounds = bounds_from_positions(&positions);

    Mesh {
        positions,
        normals,
        uvs,
        uv_sets,
        colors,
        tangents,
        indices: new_indices,
        bounds,
        vertex_format: base.vertex_format,
        lods: Vec::new(),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn bounds_from_positions(positions: &[[f32; 3]]) -> BoundingBox {
    if positions.is_empty() {
        return BoundingBox {
            min: [0.0; 3],
            max: [0.0; 3],
        };
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for p in positions {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    BoundingBox { min, max }
}

impl LodGroup {
    pub fn new(levels: Vec<LodLevel>) -> Self {
        Self { levels }
    }

    /// Select the appropriate LOD level for a given screen coverage value.
    /// Returns the index of the best LOD level.
    ///
    /// Iterates from highest detail (index 0) to lowest. Each level's
    /// `screen_threshold` is the minimum screen coverage for that level;
    /// when coverage falls below it, we move to the next coarser level.
    pub fn select(&self, screen_coverage: f32) -> usize {
        for (i, level) in self.levels.iter().enumerate() {
            if i + 1 < self.levels.len() && screen_coverage < level.screen_threshold {
                continue;
            }
            return i;
        }
        self.levels.len().saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BoundingBox, VertexFormat};

    fn dummy_mesh() -> Mesh {
        Mesh {
            positions: vec![[0.0; 3]],
            normals: vec![],
            uvs: vec![],
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0],
            bounds: BoundingBox {
                min: [0.0; 3],
                max: [1.0; 3],
            },
            vertex_format: VertexFormat::Position,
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
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 0.0, 1.0],
            },
            vertex_format: VertexFormat::PositionNormalUv,
            lods: Vec::new(),
        }
    }

    #[test]
    fn generate_lods_produces_decreasing_levels() {
        let base = grid_mesh(16); // 512 triangles
        let group = generate_lods(&base, &LodGenConfig::default());

        assert!(
            !group.levels.is_empty(),
            "expected at least one generated LOD level"
        );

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
            assert!(
                level.mesh.lods.is_empty(),
                "LOD levels must not nest further LODs"
            );
        }
    }

    #[test]
    fn generate_lods_handles_non_indexed_mesh() {
        let mut base = grid_mesh(8);
        base.indices.clear();
        let group = generate_lods(&base, &LodGenConfig::default());
        assert!(group.levels.is_empty());
    }

    #[test]
    fn generate_lods_disabled_returns_empty() {
        let base = grid_mesh(8);
        let cfg = LodGenConfig {
            enabled: false,
            ..LodGenConfig::default()
        };
        let group = generate_lods(&base, &cfg);
        assert!(group.levels.is_empty());
    }

    #[test]
    fn generate_lods_tiny_mesh_yields_no_degenerate_levels() {
        // A single triangle cannot be simplified to a smaller non-empty mesh.
        let base = dummy_triangle();
        let group = generate_lods(&base, &LodGenConfig::default());
        for level in &group.levels {
            assert!(level.mesh.indices.len() >= 3);
            assert_eq!(level.mesh.indices.len() % 3, 0);
        }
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
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 0.0, 1.0],
            },
            vertex_format: VertexFormat::Position,
            lods: Vec::new(),
        }
    }

    fn make_group() -> LodGroup {
        LodGroup::new(vec![
            LodLevel {
                mesh: dummy_mesh(),
                screen_threshold: 0.5,
            },
            LodLevel {
                mesh: dummy_mesh(),
                screen_threshold: 0.25,
            },
            LodLevel {
                mesh: dummy_mesh(),
                screen_threshold: 0.0,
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
}
