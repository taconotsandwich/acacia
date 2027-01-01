use std::sync::Arc;

use acacia_core::Aabb3D;
use glam::Vec3;

/// Words per vertex per target in the shared delta buffer: position, then normal.
pub(super) const MORPH_DELTA_WORDS: usize = 6;

/// One target's per-vertex deltas.
#[derive(Clone, Copy, Debug)]
pub struct MorphTargetDeltas<'a> {
    pub positions: &'a [[f32; 3]],
    pub normals: &'a [[f32; 3]],
}

/// A morph asset the renderer uploads once and shares across entities.
pub trait MorphTargetSource: Send + Sync {
    fn vertex_count(&self) -> u32;
    fn target_count(&self) -> usize;
    fn target(&self, index: usize) -> MorphTargetDeltas<'_>;
}

/// One active target and the weight it renders with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphWeight {
    pub target: u32,
    pub weight: f32,
}

#[derive(Clone, Copy, Debug)]
struct TargetExtent {
    /// Position delta extrema, both including the zero delta.
    min: Vec3,
    max: Vec3,
    /// Largest absolute component over the position and normal deltas.
    magnitude: f32,
    finite: bool,
    complete: bool,
}

/// A morph asset with the per-target extents its bounds come from.
pub struct MorphTargetSet {
    source: Arc<dyn MorphTargetSource>,
    extents: Vec<TargetExtent>,
}

impl MorphTargetSet {
    pub fn new(source: Arc<dyn MorphTargetSource>) -> Self {
        let vertex_count = source.vertex_count() as usize;
        let extents = (0..source.target_count())
            .map(|index| target_extent(source.target(index), vertex_count))
            .collect();
        Self { source, extents }
    }

    pub fn vertex_count(&self) -> u32 {
        self.source.vertex_count()
    }

    pub fn target_count(&self) -> usize {
        self.extents.len()
    }

    pub fn target(&self, index: usize) -> MorphTargetDeltas<'_> {
        self.source.target(index)
    }

    /// Whether `index` names a target with a delta for every vertex, which an
    /// active weight requires.
    pub fn is_complete(&self, index: usize) -> bool {
        self.extents.get(index).is_some_and(|extent| extent.complete)
    }

    /// The box every weighted delta sum lies in: the zero delta plus, per
    /// active target, its extrema scaled by the weight. One target at a
    /// non-negative weight gives the exact box of its scaled deltas. None
    /// when a target is unknown or non-finite, or when a sum could overflow.
    pub fn delta_bounds(&self, weights: &[MorphWeight]) -> Option<Aabb3D> {
        let mut min = Vec3::ZERO;
        let mut max = Vec3::ZERO;
        let mut magnitude = 0.0_f32;
        for weight in weights {
            let extent = self.extents.get(weight.target as usize)?;
            if !extent.finite || !weight.weight.is_finite() {
                return None;
            }
            let low = extent.min * weight.weight;
            let high = extent.max * weight.weight;
            min += low.min(high);
            max += low.max(high);
            magnitude += weight.weight.abs() * extent.magnitude;
        }
        (min.is_finite() && max.is_finite() && magnitude.is_finite() && magnitude >= 0.0)
            .then(|| acacia_core::engine::aabb3d(min, max))
    }

    /// These targets for a LOD level whose vertex `i` is base vertex
    /// `source_vertices[i]`, in the same target order. A base vertex past
    /// `vertex_count` or past a target's deltas has no delta, as the kernel
    /// reads none for it.
    pub(super) fn for_level(&self, source_vertices: &[u32]) -> Self {
        let vertex_count = self.vertex_count() as usize;
        let gather = |deltas: &[[f32; 3]]| -> Vec<[f32; 3]> {
            if deltas.is_empty() {
                return Vec::new();
            }
            source_vertices
                .iter()
                .map(|&source| {
                    let source = source as usize;
                    if source < vertex_count {
                        deltas.get(source).copied().unwrap_or_default()
                    } else {
                        [0.0; 3]
                    }
                })
                .collect()
        };
        let targets = (0..self.target_count())
            .map(|index| {
                let deltas = self.target(index);
                LevelTarget {
                    positions: gather(deltas.positions),
                    normals: gather(deltas.normals),
                }
            })
            .collect();
        Self::new(Arc::new(LevelTargets {
            vertex_count: source_vertices.len() as u32,
            targets,
        }))
    }

    /// Every target's deltas as [`MORPH_DELTA_WORDS`] words per vertex, target
    /// after target. Short targets are zero-filled and long ones truncated.
    pub(super) fn delta_words(&self) -> Option<Vec<u32>> {
        let vertex_count = self.vertex_count() as usize;
        let target_words = vertex_count.checked_mul(MORPH_DELTA_WORDS)?;
        if target_words == 0 {
            return Some(Vec::new());
        }
        let mut words = vec![0; target_words.checked_mul(self.target_count())?];
        for (index, target_words) in words.chunks_exact_mut(target_words).enumerate() {
            let deltas = self.target(index);
            for (vertex, delta) in deltas.positions.iter().take(vertex_count).enumerate() {
                let word = vertex * MORPH_DELTA_WORDS;
                target_words[word..word + 3].copy_from_slice(&delta.map(f32::to_bits));
            }
            for (vertex, delta) in deltas.normals.iter().take(vertex_count).enumerate() {
                let word = vertex * MORPH_DELTA_WORDS + 3;
                target_words[word..word + 3].copy_from_slice(&delta.map(f32::to_bits));
            }
        }
        Some(words)
    }
}

impl std::fmt::Debug for MorphTargetSet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MorphTargetSet")
            .field("vertex_count", &self.vertex_count())
            .field("target_count", &self.target_count())
            .finish()
    }
}

/// A morph asset's position and normal deltas gathered onto a LOD level.
struct LevelTargets {
    vertex_count: u32,
    targets: Vec<LevelTarget>,
}

/// One target's deltas for each vertex of a LOD level.
struct LevelTarget {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
}

impl MorphTargetSource for LevelTargets {
    fn vertex_count(&self) -> u32 {
        self.vertex_count
    }

    fn target_count(&self) -> usize {
        self.targets.len()
    }

    fn target(&self, index: usize) -> MorphTargetDeltas<'_> {
        let target = &self.targets[index];
        MorphTargetDeltas {
            positions: &target.positions,
            normals: &target.normals,
        }
    }
}

fn target_extent(deltas: MorphTargetDeltas<'_>, vertex_count: usize) -> TargetExtent {
    let mut min = Vec3::ZERO;
    let mut max = Vec3::ZERO;
    let mut magnitude = 0.0_f32;
    let mut finite = true;
    for &delta in deltas.positions {
        let delta = Vec3::from_array(delta);
        finite &= delta.is_finite();
        min = min.min(delta);
        max = max.max(delta);
        magnitude = magnitude.max(delta.abs().max_element());
    }
    for &delta in deltas.normals {
        let delta = Vec3::from_array(delta);
        finite &= delta.is_finite();
        magnitude = magnitude.max(delta.abs().max_element());
    }
    TargetExtent {
        min,
        max,
        magnitude,
        finite,
        complete: deltas.positions.len() == vertex_count
            && (deltas.normals.is_empty() || deltas.normals.len() == vertex_count),
    }
}

#[cfg(test)]
#[path = "../tests/skinned_mesh/morph.rs"]
mod tests;
