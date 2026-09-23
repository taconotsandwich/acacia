use super::validation::SkeletonLookup;
use super::*;

/// A weight this close to either end snaps to that single source, so chains
/// whose rest proportions agree up to rounding compile to plain pairs.
const SNAP: f32 = 1e-5;

/// The source joints one target chain bone samples.
pub(super) struct ChainSample {
    pub target: u16,
    pub source: u16,
    /// The second source and its weight, strictly between 0 and 1.
    pub blend: Option<(u16, f32)>,
}

pub(super) enum ResolvedChain {
    /// Every target chain bone, root first, with the source joints it samples,
    /// and the source chain bones, root first.
    Mapped {
        samples: Vec<ChainSample>,
        sources: Vec<u16>,
    },
    /// An optional chain whose source is missing: these targets stay at rest.
    Unmapped(Vec<u16>),
    /// An optional chain whose target is missing.
    Skipped,
}

impl RetargetChainMapping {
    pub(super) fn resolve(
        &self,
        source: &SkeletonLookup,
        target: &SkeletonLookup,
    ) -> Result<ResolvedChain, RetargetError> {
        let target_bones = chain_bones(target, &self.target, self.optional)?;
        let source_bones = chain_bones(source, &self.source, self.optional)?;
        let (target_bones, source_bones) = match (target_bones, source_bones) {
            (None, _) => return Ok(ResolvedChain::Skipped),
            (Some(target_bones), None) => return Ok(ResolvedChain::Unmapped(target_bones)),
            (Some(target_bones), Some(source_bones)) => (target_bones, source_bones),
        };
        let source_parameters = parameters(source, &source_bones);
        let samples = target_bones
            .iter()
            .zip(parameters(target, &target_bones))
            .map(|(&target, parameter)| {
                let (first, blend) = bracket(&source_parameters, parameter);
                ChainSample {
                    target,
                    source: source_bones[first],
                    blend: blend.map(|(second, weight)| (source_bones[second], weight)),
                }
            })
            .collect();
        Ok(ResolvedChain::Mapped {
            samples,
            sources: source_bones,
        })
    }
}

/// The parent walk from tip up to root, reported root first; `None` when an
/// optional chain has a missing end.
pub(super) fn chain_bones(
    lookup: &SkeletonLookup,
    chain: &RetargetChain,
    optional: bool,
) -> Result<Option<Vec<u16>>, RetargetError> {
    let root = lookup.resolve_optional(&chain.root, optional)?;
    let tip = lookup.resolve_optional(&chain.tip, optional)?;
    let (Some(root), Some(tip)) = (root, tip) else {
        return Ok(None);
    };
    let mut bones = vec![tip];
    let mut bone = tip;
    while bone != root {
        bone = lookup.parents[bone as usize].ok_or_else(|| RetargetError::ChainTipOutsideRoot {
            side: lookup.side,
            root: chain.root.clone(),
            tip: chain.tip.clone(),
        })?;
        bones.push(bone);
    }
    bones.reverse();
    Ok(Some(bones))
}

/// Each joint's cumulative model-space rest distance from the root divided by
/// the chain's total. A chain without length spaces its joints evenly; a
/// single bone sits at 0.
pub(super) fn parameters(lookup: &SkeletonLookup, bones: &[u16]) -> Vec<f32> {
    let last = bones.len() - 1;
    if last == 0 {
        return vec![0.0];
    }
    let position = |bone: u16| lookup.models[bone as usize].w_axis.truncate();
    let mut distances = Vec::with_capacity(bones.len());
    let mut total = 0.0;
    distances.push(total);
    for pair in bones.windows(2) {
        total += position(pair[0]).distance(position(pair[1]));
        distances.push(total);
    }
    if total > 0.0 && total.is_finite() {
        distances.iter().map(|distance| distance / total).collect()
    } else {
        (0..=last).map(|index| index as f32 / last as f32).collect()
    }
}

/// The summed model-space rest distances between consecutive chain joints.
pub(super) fn rest_length(lookup: &SkeletonLookup, bones: &[u16]) -> f32 {
    let position = |bone: u16| lookup.models[bone as usize].w_axis.truncate();
    bones
        .windows(2)
        .map(|pair| position(pair[0]).distance(position(pair[1])))
        .sum()
}

/// The source joint at or before `parameter` and, strictly between two joints,
/// the next one with its weight. A parameter at or past either end clamps to
/// that end. The bracketing joints always differ in parameter, so a
/// zero-length segment is never interpolated.
fn bracket(source: &[f32], parameter: f32) -> (usize, Option<(usize, f32)>) {
    let last = source.len() - 1;
    if parameter <= source[0] {
        return (0, None);
    }
    if parameter >= source[last] {
        return (last, None);
    }
    let second = source.partition_point(|&joint| joint <= parameter);
    let first = second - 1;
    let weight = (parameter - source[first]) / (source[second] - source[first]);
    if weight <= SNAP {
        (first, None)
    } else if weight >= 1.0 - SNAP {
        (second, None)
    } else {
        (first, Some((second, weight)))
    }
}
