//! Bake progress reporting. The bake pipeline runs as five distinct
//! stages; the editor's "Bake" button wants per-stage progress so it can
//! show a progress bar instead of a spinner. This module exposes the
//! [`BakeStage`] enum, a [`BakeProgress`] payload, and a
//! [`BakeProgressCallback`] type that the builder can hold and call into.
//!
//! The actual hook-up to [`crate::NavMeshBuilder3D::bake`] is in
//! `bake/mod.rs`; this module just defines the contract.

/// Discrete bake pipeline stages, reported in pipeline order. The
/// [`Self::Complete`] variant is emitted once after stage 5 finishes so
/// the editor can clear the progress bar without polling.
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum BakeStage {
    /// Stage 1 -- rasterize input triangles into the heightfield, apply
    /// slope / clearance filters, and apply obstacle carving.
    #[default]
    Voxelize = 0,
    /// Stage 2 -- distance field + watershed/monotone partition into
    /// contiguous walkable regions.
    BuildRegions = 1,
    /// Stage 3 -- trace and Douglas-Peucker-simplify each region boundary.
    TraceContours = 2,
    /// Stage 4 -- ear-clip triangulate, merge into convex polygons, build
    /// adjacency.
    PolygonMesh = 3,
    /// Stage 5 -- per-polygon detail mesh via heightfield sampling.
    DetailMesh = 4,
    /// Sentinel emitted once the pipeline finishes successfully.
    Complete = 5,
}

/// Snapshot of bake progress passed to the [`BakeProgressCallback`].
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct BakeProgress {
    /// Current pipeline stage being entered.
    pub stage: BakeStage,
    /// Progress fraction in `0.0..=1.0`. Computed as
    /// `(stage as u8) as f32 / BakeProgress::STAGE_COUNT as f32`.
    pub fraction: f32,
}

impl BakeProgress {
    /// Total number of pipeline steps (excluding [`BakeStage::Complete`]).
    pub const STAGE_COUNT: u32 = 5;

    /// Construct a progress snapshot for the given stage. Fraction is
    /// derived from the stage discriminant divided by [`Self::STAGE_COUNT`].
    pub fn for_stage(stage: BakeStage) -> Self {
        let fraction = (stage as u8) as f32 / Self::STAGE_COUNT as f32;
        Self { stage, fraction }
    }
}

/// Boxed callback the bake pipeline calls into at the start of each
/// stage and once when complete. `Send + Sync` so the callback survives
/// the move onto the background worker thread used by
/// [`crate::NavMeshBuilder3D::bake_async`].
///
/// The editor's typical wire-up is a `flume::unbounded::<BakeProgress>()`
/// channel: the callback pushes into the sender and the editor polls the
/// receiver each frame.
pub type BakeProgressCallback = Box<dyn Fn(BakeProgress) + Send + Sync>;

#[cfg(test)]
#[path = "../tests/bake/progress/mod.rs"]
mod tests;
