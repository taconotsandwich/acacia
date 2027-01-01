use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

/// One joint's influence on one vertex, matching `Acacia.Engine.Rendering3D.SkinInfluence`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SkinInfluence {
    /// The joint's index in the skin matrix palette.
    pub joint: u16,
    /// How much of the joint's transform the vertex takes.
    pub weight: f32,
}

impl SkinInfluence {
    /// `joint` moving a vertex by the share `weight` of its transform.
    #[must_use]
    pub const fn new(joint: u16, weight: f32) -> Self {
        Self { joint, weight }
    }
}

/// Every vertex's joint influences, matching `Acacia.Engine.Rendering3D.SkinInfluences`.
///
/// One flat list holds the influences vertex after vertex, and a count per
/// vertex, up to 255, says how many of them are that vertex's. Each vertex's
/// influences run strongest first and their weights sum to 1. A vertex with no
/// influence, or whose weights are all zero, keeps them as they are: the mesh
/// deformer leaves a renderer with such a vertex undeformed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "StoredSkinInfluences")]
pub struct SkinInfluences {
    counts: Vec<u8>,
    influences: Vec<SkinInfluence>,
    /// Where each vertex's influences start in `influences`.
    #[serde(skip)]
    starts: Vec<usize>,
}

/// Why [`SkinInfluences`] refused its counts and influences.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SkinInfluencesError {
    #[error("the vertex counts sum to {counted} influences but the list holds {listed}")]
    CountMismatch { counted: usize, listed: usize },
    #[error("influence {slot} of vertex {vertex} has a weight that is not finite")]
    WeightNotFinite { vertex: usize, slot: usize },
    #[error("influence {slot} of vertex {vertex} has a negative weight")]
    WeightNegative { vertex: usize, slot: usize },
    #[error("the weights of vertex {vertex} sum past the largest finite value")]
    WeightSumNotFinite { vertex: usize },
    #[error("influence {slot} of vertex {vertex} has a weight above 1")]
    WeightAboveOne { vertex: usize, slot: usize },
    #[error("the influences of vertex {vertex} are not strongest first")]
    NotStrongestFirst { vertex: usize },
}

impl SkinInfluences {
    /// Takes `counts[v]` influences of `influences` for each vertex `v`, in
    /// order, sorts each vertex's strongest first and scales its weights to
    /// sum to 1.
    ///
    /// Fails when the counts do not sum to the list's length, or a weight is
    /// negative or not finite, or a vertex's weights sum past `f32::MAX`.
    pub fn new(counts: Vec<u8>, mut influences: Vec<SkinInfluence>) -> Result<Self, SkinInfluencesError> {
        let starts = vertex_starts(&counts, influences.len())?;
        for (vertex, (&start, &count)) in starts.iter().zip(&counts).enumerate() {
            normalize_vertex(vertex, &mut influences[start..start + usize::from(count)])?;
        }
        Ok(Self {
            counts,
            influences,
            starts,
        })
    }

    /// How many vertices the influences cover.
    pub fn vertex_count(&self) -> usize {
        self.counts.len()
    }

    /// The influences of vertex `index`, strongest first, or `None` past the
    /// last vertex.
    pub fn vertex(&self, index: usize) -> Option<&[SkinInfluence]> {
        let start = *self.starts.get(index)?;
        let count = usize::from(self.counts[index]);
        Some(&self.influences[start..start + count])
    }

    /// The most influences any one vertex has, or 0 without vertices.
    pub fn max_per_vertex(&self) -> u8 {
        self.counts.iter().copied().max().unwrap_or(0)
    }
}

/// The stored form: what [`SkinInfluences::new`] produced, checked again on
/// the way in so that bytes of another shape never read as influences.
#[derive(Deserialize)]
struct StoredSkinInfluences {
    counts: Vec<u8>,
    influences: Vec<SkinInfluence>,
}

impl TryFrom<StoredSkinInfluences> for SkinInfluences {
    type Error = SkinInfluencesError;

    fn try_from(stored: StoredSkinInfluences) -> Result<Self, Self::Error> {
        let starts = vertex_starts(&stored.counts, stored.influences.len())?;
        for (vertex, (&start, &count)) in starts.iter().zip(&stored.counts).enumerate() {
            check_stored_vertex(vertex, &stored.influences[start..start + usize::from(count)])?;
        }
        Ok(Self {
            counts: stored.counts,
            influences: stored.influences,
            starts,
        })
    }
}

/// Where each vertex's influences start, once the counts sum to `listed`.
fn vertex_starts(counts: &[u8], listed: usize) -> Result<Vec<usize>, SkinInfluencesError> {
    let mut starts = Vec::with_capacity(counts.len());
    let mut counted = 0;
    for &count in counts {
        starts.push(counted);
        counted += usize::from(count);
    }
    if counted != listed {
        return Err(SkinInfluencesError::CountMismatch { counted, listed });
    }
    Ok(starts)
}

fn check_weight(vertex: usize, slot: usize, weight: f32) -> Result<(), SkinInfluencesError> {
    if !weight.is_finite() {
        return Err(SkinInfluencesError::WeightNotFinite { vertex, slot });
    }
    if weight < 0.0 {
        return Err(SkinInfluencesError::WeightNegative { vertex, slot });
    }
    Ok(())
}

/// Sorts one vertex's influences strongest first, keeping the order of equal
/// weights, and divides each weight by their sum when it is above zero.
fn normalize_vertex(vertex: usize, influences: &mut [SkinInfluence]) -> Result<(), SkinInfluencesError> {
    for (slot, influence) in influences.iter().enumerate() {
        check_weight(vertex, slot, influence.weight)?;
    }
    influences.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    let total: f32 = influences.iter().map(|influence| influence.weight).sum();
    if !total.is_finite() {
        return Err(SkinInfluencesError::WeightSumNotFinite { vertex });
    }
    if total > 0.0 {
        for influence in influences {
            influence.weight /= total;
        }
    }
    Ok(())
}

/// What every vertex [`SkinInfluences::new`] produced holds: finite weights
/// from 0 to 1, strongest first. A weight divided by a sum it is part of is at
/// most 1.
fn check_stored_vertex(vertex: usize, influences: &[SkinInfluence]) -> Result<(), SkinInfluencesError> {
    for (slot, influence) in influences.iter().enumerate() {
        check_weight(vertex, slot, influence.weight)?;
        if influence.weight > 1.0 {
            return Err(SkinInfluencesError::WeightAboveOne { vertex, slot });
        }
    }
    if influences
        .windows(2)
        .any(|pair| pair[0].weight.total_cmp(&pair[1].weight).is_lt())
    {
        return Err(SkinInfluencesError::NotStrongestFirst { vertex });
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/skin/mod.rs"]
mod tests;
