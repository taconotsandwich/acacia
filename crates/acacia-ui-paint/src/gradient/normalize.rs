//! Turning an authored stop list into the canonical one.
//!
//! Every rule here is CSS's, and each exists because an author may leave a
//! gradient underspecified or self-contradictory and the rasterizer must still
//! be handed something total: positions may be omitted, may run backwards, may
//! sit outside the line, and may pile up at one point to mean a hard edge. What
//! comes out is ascending, complete and spans the line, so nothing downstream
//! carries a special case.

use super::{GradientColorSpace, GradientGeometry, GradientStop, NormalizedGradient, NormalizedStop};

impl NormalizedGradient {
    /// The canonical form of the gradient `geometry` and `stops` describe, or
    /// `None` when the author gave fewer than the two stops a gradient needs.
    pub fn normalize(geometry: GradientGeometry, stops: &[GradientStop]) -> Option<Self> {
        Self::normalize_with(geometry, stops, false, GradientColorSpace::Srgb)
    }

    /// Canonicalize `stops` with explicit repeating and color interpolation controls.
    pub fn normalize_with(
        geometry: GradientGeometry,
        stops: &[GradientStop],
        repeating: bool,
        color_space: GradientColorSpace,
    ) -> Option<Self> {
        if stops.len() < 2 {
            return None;
        }
        let placed = placed_positions(stops, repeating);
        let mut normalized: Vec<NormalizedStop> = stops
            .iter()
            .zip(resolved_positions(&placed))
            .map(|(stop, position)| NormalizedStop {
                color: stop.color.map(canonical),
                position,
            })
            .collect();
        collapse(&mut normalized);
        if !repeating {
            span_the_line(&mut normalized);
        }
        Some(Self {
            geometry,
            stops: normalized,
            repeating,
            color_space,
        })
    }
}

/// A value in `0..=1` whose bits are its identity.
///
/// Adding zero is what makes that true: it turns `-0.0` into `0.0`, so two
/// stops that compare equal can never encode to different key bytes. A value
/// that is not a number has no place on a colour line and is read as the low
/// end, which the ordering pass then lifts to wherever the line had reached.
fn canonical(value: f32) -> f32 {
    if value.is_nan() {
        return 0.0;
    }
    value.clamp(0.0, 1.0) + 0.0
}

fn canonical_position(value: f32, repeating: bool) -> f32 {
    if repeating {
        if value.is_finite() { value + 0.0 } else { 0.0 }
    } else {
        canonical(value)
    }
}

/// The authored positions, with the two ends pinned and the sequence made
/// non-decreasing.
///
/// An unplaced first or last stop sits at the end of the line it is nearest,
/// and a stop placed before the one ahead of it takes that one's position
/// instead -- which is how CSS spells a hard edge that was authored backwards.
fn placed_positions(stops: &[GradientStop], repeating: bool) -> Vec<Option<f32>> {
    let mut placed: Vec<Option<f32>> = stops
        .iter()
        .map(|stop| stop.position.map(|p| canonical_position(p, repeating)))
        .collect();
    let last = placed.len() - 1;
    placed[0] = Some(placed[0].unwrap_or(0.0));
    placed[last] = Some(placed[last].unwrap_or(1.0));

    let mut reached = placed[0].unwrap_or(0.0);
    for slot in &mut placed {
        if let Some(position) = *slot {
            reached = position.max(reached);
            *slot = Some(reached);
        }
    }
    placed
}

/// Every position, with each run of unplaced stops spread evenly between the
/// placed stops on either side of it.
///
/// Both ends are placed by [`placed_positions`], so every run has a fixed stop
/// before and after it.
fn resolved_positions(placed: &[Option<f32>]) -> Vec<f32> {
    let mut resolved = Vec::with_capacity(placed.len());
    let mut reached = 0.0;
    let mut index = 0;
    while index < placed.len() {
        if let Some(position) = placed[index] {
            resolved.push(position);
            reached = position;
            index += 1;
            continue;
        }
        let mut end = index;
        while end < placed.len() && placed[end].is_none() {
            end += 1;
        }
        let next = placed.get(end).copied().flatten().unwrap_or(1.0);
        let steps = (end - index + 1) as f32;
        for step in 1..=(end - index) {
            resolved.push(reached + (next - reached) * step as f32 / steps);
        }
        index = end;
    }
    resolved
}

/// Drop the stops a reader could never see.
///
/// A stop identical to the one before it says nothing; a third stop at a
/// position already holding two replaces the second, because only the colour
/// arriving at a position and the colour leaving it are ever sampled. What
/// survives is at most two stops per position, which is exactly a hard edge.
fn collapse(stops: &mut Vec<NormalizedStop>) {
    let mut kept: Vec<NormalizedStop> = Vec::with_capacity(stops.len());
    for stop in stops.drain(..) {
        if kept.last() == Some(&stop) {
            continue;
        }
        let doubled = kept.len() >= 2
            && kept[kept.len() - 1].position == stop.position
            && kept[kept.len() - 2].position == stop.position;
        if doubled {
            let last = kept.len() - 1;
            kept[last] = stop;
            continue;
        }
        kept.push(stop);
    }
    *stops = kept;
}

/// Extend the first and last colours to the ends of the line.
///
/// CSS paints the first colour before the first stop and the last colour after
/// the last one. The ramp is a texture sampled across the whole line, so those
/// runs have to be texels: the ends are made stops of their own. A list of one
/// stop cannot sit at both ends at once, so this also restores the two stops a
/// gradient always has.
fn span_the_line(stops: &mut Vec<NormalizedStop>) {
    if let Some(first) = stops.first().copied()
        && first.position > 0.0
    {
        stops.insert(
            0,
            NormalizedStop {
                color: first.color,
                position: 0.0,
            },
        );
    }
    if let Some(last) = stops.last().copied()
        && last.position < 1.0
    {
        stops.push(NormalizedStop {
            color: last.color,
            position: 1.0,
        });
    }
}
