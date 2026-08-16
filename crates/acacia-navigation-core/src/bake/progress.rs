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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BakeStage {
    /// Stage 1 -- rasterize input triangles into the heightfield, apply
    /// slope / clearance filters, and apply obstacle carving.
    Voxelize,
    /// Stage 2 -- distance field + watershed/monotone partition into
    /// contiguous walkable regions.
    BuildRegions,
    /// Stage 3 -- trace and Douglas-Peucker-simplify each region boundary.
    TraceContours,
    /// Stage 4 -- ear-clip triangulate, merge into convex polygons, build
    /// adjacency.
    PolygonMesh,
    /// Stage 5 -- per-polygon detail mesh via heightfield sampling.
    DetailMesh,
    /// Sentinel emitted once the pipeline finishes successfully.
    Complete,
}

impl BakeStage {
    /// Position of this stage in the pipeline, 0..=5. Used to compute the
    /// fraction passed to the callback.
    pub fn index(self) -> u32 {
        match self {
            Self::Voxelize => 0,
            Self::BuildRegions => 1,
            Self::TraceContours => 2,
            Self::PolygonMesh => 3,
            Self::DetailMesh => 4,
            Self::Complete => 5,
        }
    }

    /// Total number of pipeline steps (excluding [`Self::Complete`]).
    pub const STAGE_COUNT: u32 = 5;
}

/// Snapshot of bake progress passed to the [`BakeProgressCallback`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakeProgress {
    /// Current pipeline stage being entered.
    pub stage: BakeStage,
    /// Progress fraction in `0.0..=1.0`. Computed as
    /// `stage.index() / BakeStage::STAGE_COUNT`.
    pub fraction: f32,
}

impl BakeProgress {
    /// Construct a progress snapshot for the given stage. Fraction is
    /// derived from [`BakeStage::index`] divided by
    /// [`BakeStage::STAGE_COUNT`].
    pub fn for_stage(stage: BakeStage) -> Self {
        let fraction = stage.index() as f32 / BakeStage::STAGE_COUNT as f32;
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
mod tests {
    use super::*;

    #[test]
    fn stage_indices_are_zero_through_five() {
        assert_eq!(BakeStage::Voxelize.index(), 0);
        assert_eq!(BakeStage::BuildRegions.index(), 1);
        assert_eq!(BakeStage::TraceContours.index(), 2);
        assert_eq!(BakeStage::PolygonMesh.index(), 3);
        assert_eq!(BakeStage::DetailMesh.index(), 4);
        assert_eq!(BakeStage::Complete.index(), 5);
    }

    #[test]
    fn progress_fractions_are_monotonic() {
        let frac = |s| BakeProgress::for_stage(s).fraction;
        assert!(frac(BakeStage::Voxelize) < frac(BakeStage::BuildRegions));
        assert!(frac(BakeStage::BuildRegions) < frac(BakeStage::TraceContours));
        assert!(frac(BakeStage::TraceContours) < frac(BakeStage::PolygonMesh));
        assert!(frac(BakeStage::PolygonMesh) < frac(BakeStage::DetailMesh));
        assert!(frac(BakeStage::DetailMesh) < frac(BakeStage::Complete));
    }

    #[test]
    fn progress_fraction_for_voxelize_is_zero() {
        assert_eq!(BakeProgress::for_stage(BakeStage::Voxelize).fraction, 0.0);
    }

    #[test]
    fn progress_fraction_for_complete_is_one() {
        assert_eq!(BakeProgress::for_stage(BakeStage::Complete).fraction, 1.0);
    }

    #[test]
    fn callback_signature_is_send_sync() {
        // Compile-time check: the type alias requires Send + Sync. If
        // someone tightens the trait bounds elsewhere this test will
        // fail to compile.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<BakeProgressCallback>();
    }
}
