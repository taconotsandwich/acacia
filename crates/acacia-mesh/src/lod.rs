use crate::Mesh;

/// A single LOD level with its mesh and the screen coverage threshold
/// at which to switch to a coarser level.
pub struct LodLevel {
    /// The mesh for this LOD level.
    pub mesh: Mesh,
    /// Screen coverage threshold (0.0-1.0). When the projected screen size
    /// falls below this threshold, the next coarser LOD is used.
    pub screen_threshold: f32,
}

/// A group of LOD levels for a single renderable object.
/// Levels are ordered from highest detail (index 0) to lowest.
pub struct LodGroup {
    pub levels: Vec<LodLevel>,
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
