//! Where a volume's probes bake, and what the ones stuck in geometry store.
//!
//! A probe inside a wall sees the back faces of single-sided surfaces,
//! which are black, and would leak that darkness into the room beside it.
//! Before the bake each probe casts a fixed set of rays: the share that
//! meets a back face is how deep in geometry it sits, and one minus that
//! share is the validity it stores. A probe with too many back faces moves
//! out through the nearest one when that is within half a grid step and the
//! new place sees fewer back faces. After the bake, a probe that is still
//! invalid takes its light from the probes around it. Two-sided surfaces
//! have no inside, so they never count against a probe.

use acacia_light3d::ProbeVolumeSample;
use glam::Vec3;

use crate::backend::{Hit, Ray, TraceBackend};
use crate::integrator::fibonacci_direction;
use crate::scene::BakeScene;
use crate::{BakeCancelled, BakeControl};

/// The rays each probe casts to measure its validity.
const VALIDITY_RAYS: usize = 64;
/// Probes one worker surveys in one batch of rays.
const PROBES_PER_BATCH: usize = 256;
/// The lowest validity of a probe whose own light is kept.
pub(crate) const MIN_VALIDITY: f32 = 0.75;
/// The furthest a probe moves, as a share of its volume's grid step.
const MAX_MOVE: f32 = 0.5;
/// How far past the back face a probe lands, as a share of the grid step.
const MOVE_MARGIN: f32 = 0.1;
/// How many probes in from a valid one dilation reaches.
const DILATION_PASSES: usize = 2;

/// Where one probe bakes and how far it can be trusted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlacedProbe {
    pub(crate) position: Vec3,
    /// The share of the probe's validity rays that do not meet the back of
    /// a single-sided surface.
    pub(crate) validity: f32,
}

/// What a probe sees of the back faces around it.
struct Survey {
    validity: f32,
    /// The direction to the nearest back face and its distance.
    nearest_back_face: Option<(Vec3, f32)>,
}

/// Place the probes of one volume, whose grid step is `step`, starting from
/// their grid `positions`.
pub(crate) fn place_probes<B: TraceBackend + ?Sized>(
    scene: &BakeScene,
    backend: &B,
    positions: &[Vec3],
    step: f32,
    control: &BakeControl,
) -> Result<Vec<PlacedProbe>, BakeCancelled> {
    let surveys = survey(scene, backend, positions, control)?;
    let mut placed: Vec<PlacedProbe> = positions
        .iter()
        .zip(&surveys)
        .map(|(&position, survey)| PlacedProbe {
            position,
            validity: survey.validity,
        })
        .collect();
    let mut moves = Vec::new();
    let mut candidates = Vec::new();
    for (index, survey) in surveys.iter().enumerate() {
        if survey.validity >= MIN_VALIDITY {
            continue;
        }
        if let Some((direction, distance)) = survey.nearest_back_face {
            let travel = distance + MOVE_MARGIN * step;
            if travel <= MAX_MOVE * step {
                moves.push(index);
                candidates.push(positions[index] + direction * travel);
            }
        }
    }
    let moved = survey(scene, backend, &candidates, control)?;
    for ((index, position), survey) in moves.into_iter().zip(candidates).zip(moved) {
        if survey.validity > placed[index].validity {
            placed[index] = PlacedProbe {
                position,
                validity: survey.validity,
            };
        }
    }
    control.checkpoint()?;
    Ok(placed)
}

/// Survey each of `positions`, spread over the available threads. Every
/// probe is surveyed on its own, so the threads do not change the result.
fn survey<B: TraceBackend + ?Sized>(
    scene: &BakeScene,
    backend: &B,
    positions: &[Vec3],
    control: &BakeControl,
) -> Result<Vec<Survey>, BakeCancelled> {
    let directions: Vec<Vec3> = (0..VALIDITY_RAYS)
        .map(|index| fibonacci_direction(index, VALIDITY_RAYS, 0.0))
        .collect();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let per_thread = positions.len().div_ceil(threads).max(PROBES_PER_BATCH);
    let directions = directions.as_slice();
    std::thread::scope(|scope| {
        let workers: Vec<_> = positions
            .chunks(per_thread)
            .map(|part| scope.spawn(move || survey_part(scene, backend, directions, part, control)))
            .collect();
        workers
            .into_iter()
            .map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|parts| parts.into_iter().flatten().collect())
    })
}

fn survey_part<B: TraceBackend + ?Sized>(
    scene: &BakeScene,
    backend: &B,
    directions: &[Vec3],
    positions: &[Vec3],
    control: &BakeControl,
) -> Result<Vec<Survey>, BakeCancelled> {
    let mut surveys = Vec::with_capacity(positions.len());
    let mut rays = Vec::with_capacity(PROBES_PER_BATCH * directions.len());
    let mut hits = Vec::with_capacity(rays.capacity());
    for batch in positions.chunks(PROBES_PER_BATCH) {
        control.checkpoint()?;
        rays.clear();
        rays.extend(batch.iter().flat_map(|&origin| {
            directions.iter().map(move |&direction| Ray {
                origin,
                direction,
                t_max: f32::INFINITY,
            })
        }));
        hits.clear();
        hits.resize(rays.len(), None);
        backend.closest_hits(&rays, &mut hits);
        surveys.extend(
            hits.chunks(directions.len())
                .map(|hits| survey_probe(scene, directions, hits)),
        );
    }
    Ok(surveys)
}

fn survey_probe(scene: &BakeScene, directions: &[Vec3], hits: &[Option<Hit>]) -> Survey {
    let mut back_faces = 0;
    let mut nearest_back_face: Option<(Vec3, f32)> = None;
    for (&direction, hit) in directions.iter().zip(hits) {
        let Some(hit) = hit else {
            continue;
        };
        let triangle = &scene.triangles()[hit.triangle as usize];
        if triangle.normal.dot(direction) <= 0.0 || scene.material(triangle.material).two_sided {
            continue;
        }
        back_faces += 1;
        if nearest_back_face.is_none_or(|(_, distance)| hit.t < distance) {
            nearest_back_face = Some((direction, hit.t));
        }
    }
    Survey {
        validity: 1.0 - back_faces as f32 / directions.len() as f32,
        nearest_back_face,
    }
}

/// Give each invalid probe of one volume, `counts` probes along each axis
/// (x fastest), the light of the valid probes beside it, weighted by the
/// inverse square of their distance in grid steps. A probe filled by one
/// pass feeds the next; one too far from any valid probe keeps what it
/// baked. Validity stays as measured.
pub(crate) fn dilate(counts: [u32; 3], samples: &mut [ProbeVolumeSample]) {
    let [nx, ny, nz] = counts.map(|count| count as usize);
    assert_eq!(samples.len(), nx * ny * nz, "one sample per probe");
    let mut lit: Vec<bool> = samples
        .iter()
        .map(|sample| sample.validity >= MIN_VALIDITY)
        .collect();
    for _ in 0..DILATION_PASSES {
        let mut fills = Vec::new();
        for index in (0..samples.len()).filter(|&index| !lit[index]) {
            let cell = [index % nx, index / nx % ny, index / (nx * ny)];
            let mut weight = 0.0;
            let mut fill = ProbeVolumeSample::default();
            for (neighbour, distance_squared) in neighbours(counts, cell) {
                if !lit[neighbour] {
                    continue;
                }
                let share = 1.0 / distance_squared as f32;
                let source = &samples[neighbour];
                weight += share;
                fill.l0 += source.l0 * share;
                for (coefficient, source) in
                    fill.sky_visibility.iter_mut().zip(source.sky_visibility)
                {
                    *coefficient += source * share;
                }
                for (l1, source) in fill.l1.iter_mut().zip(source.l1) {
                    *l1 += source * share;
                }
            }
            if weight > 0.0 {
                fills.push((index, fill, weight));
            }
        }
        if fills.is_empty() {
            break;
        }
        for (index, fill, weight) in fills {
            let sample = &mut samples[index];
            sample.l0 = fill.l0 / weight;
            sample.l1 = fill.l1.map(|l1| l1 / weight);
            sample.sky_visibility = fill.sky_visibility.map(|coefficient| coefficient / weight);
            lit[index] = true;
        }
    }
}

/// The index of each probe in the 3x3x3 block around `cell`, other than
/// `cell` itself, with its squared distance in grid steps.
fn neighbours(counts: [u32; 3], cell: [usize; 3]) -> impl Iterator<Item = (usize, u32)> {
    let [nx, ny, nz] = counts.map(|count| count as usize);
    let range = |at: usize, count: usize| at.saturating_sub(1)..(at + 2).min(count);
    range(cell[2], nz).flat_map(move |z| {
        range(cell[1], ny).flat_map(move |y| {
            range(cell[0], nx).filter_map(move |x| {
                let distance_squared = [(x, cell[0]), (y, cell[1]), (z, cell[2])]
                    .into_iter()
                    .map(|(at, from)| (at.abs_diff(from) as u32).pow(2))
                    .sum::<u32>();
                (distance_squared > 0).then_some(((z * ny + y) * nx + x, distance_squared))
            })
        })
    })
}

#[cfg(test)]
#[path = "../tests/scene_bake/placement/mod.rs"]
mod tests;
