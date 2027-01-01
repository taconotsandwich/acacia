//! The path tracer: the radiance reaching each probe from every direction,
//! projected onto L1 spherical harmonics.
//!
//! Probes are baked in tasks of a few probes. A task traces all its paths as
//! a wavefront, one batch of rays per path vertex, so a backend always sees
//! large batches. Every path draws from its own random stream, keyed by the
//! seed, the probe's index and the sample's index, so neither the number of
//! threads nor the order tasks finish in changes a single bit of the result.

use acacia_core::engine::ToGlam;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering};

use glam::Vec3;

use crate::backend::{Hit, TraceBackend, TraceRay};
use crate::rng::{Pcg32, mix};
use crate::sampling::cosine_hemisphere;
use crate::scene::BakeScene;
use crate::sh::ShL1;
use crate::{BakeCancelled, BakeControl};

const PROBES_PER_TASK: usize = 16;
/// The first path vertex that may end a path by Russian roulette.
const ROULETTE_VERTEX: u32 = 3;
const ROULETTE_MAX_SURVIVAL: f32 = 0.95;
/// The random stream of a probe's direction phase; path streams use sample
/// indices, which stay below it.
const PHASE_STREAM: u64 = 1 << 32;
/// The random stream of a probe's direct-light visibility samples (`Baked`
/// lights), disjoint from `PHASE_STREAM` and path sample indices.
const DIRECT_STREAM: u64 = (1 << 32) + 1;
const GOLDEN_RATIO_FRACTION: f64 = 0.618_033_988_749_894_9;

/// How hard a bake works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BakeSettings {
    /// Paths traced from each probe.
    pub samples: u32,
    /// The most diffuse reflections a path takes. Zero sees only emissive
    /// surfaces and the environment.
    pub bounces: u32,
    /// Seeds every random stream: one seed always bakes the same result.
    pub seed: u64,
    /// Worker threads; zero uses the available parallelism. The result does
    /// not depend on it.
    pub threads: usize,
}

impl Default for BakeSettings {
    fn default() -> Self {
        Self {
            samples: 256,
            bounces: 3,
            seed: 0,
            threads: 0,
        }
    }
}

/// Bake the light reaching each of `positions`. `backend` traces `scene`'s
/// triangles.
pub fn bake_probes<B: TraceBackend + ?Sized>(
    scene: &BakeScene,
    backend: &B,
    positions: &[Vec3],
    settings: &BakeSettings,
    control: &BakeControl,
) -> Result<Vec<ShL1>, BakeCancelled> {
    control.checkpoint()?;
    control.report(0, positions.len());
    let mut probes = vec![ShL1::default(); positions.len()];
    if settings.samples == 0 {
        return Ok(probes);
    }
    let tasks = positions.len().div_ceil(PROBES_PER_TASK);
    let threads = match settings.threads {
        0 => std::thread::available_parallelism().map_or(1, usize::from),
        threads => threads,
    }
    .min(tasks);
    if threads <= 1 {
        for (task, out) in probes.chunks_mut(PROBES_PER_TASK).enumerate() {
            let first = task * PROBES_PER_TASK;
            bake_task(
                scene,
                backend,
                &positions[first..first + out.len()],
                first,
                settings,
                out,
                control,
            )?;
            control.report(first + out.len(), positions.len());
        }
        return Ok(probes);
    }
    let next_task = AtomicUsize::new(0);
    let completed = AtomicUsize::new(0);
    std::thread::scope(|scope| -> Result<(), BakeCancelled> {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut finished = Vec::new();
                    loop {
                        let task = next_task.fetch_add(1, Ordering::Relaxed);
                        if task >= tasks {
                            return Ok::<_, BakeCancelled>(finished);
                        }
                        control.checkpoint()?;
                        let first = task * PROBES_PER_TASK;
                        let task_positions = &positions[first..(first + PROBES_PER_TASK).min(positions.len())];
                        let mut out = vec![ShL1::default(); task_positions.len()];
                        bake_task(scene, backend, task_positions, first, settings, &mut out, control)?;
                        let done = completed.fetch_add(out.len(), Ordering::Relaxed) + out.len();
                        control.report(done, positions.len());
                        finished.push((first, out));
                    }
                })
            })
            .collect();
        for worker in workers {
            let finished = worker.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
            for (first, out) in finished {
                probes[first..first + out.len()].copy_from_slice(&out);
            }
        }
        Ok(())
    })?;
    control.checkpoint()?;
    Ok(probes)
}

struct Path {
    probe: usize,
    /// The primary ray's direction, the one the radiance is projected along.
    direction: Vec3,
    throughput: Vec3,
    radiance: Vec3,
    rng: Pcg32,
}

/// Bake the probes at `positions`, the first of which is probe `first` of
/// the whole bake.
fn bake_task<B: TraceBackend + ?Sized>(
    scene: &BakeScene,
    backend: &B,
    positions: &[Vec3],
    first: usize,
    settings: &BakeSettings,
    out: &mut [ShL1],
    control: &BakeControl,
) -> Result<(), BakeCancelled> {
    control.checkpoint()?;
    let samples = settings.samples as usize;
    let mut paths = Vec::with_capacity(positions.len() * samples);
    let mut rays = Vec::with_capacity(positions.len() * samples);
    for (probe, &position) in positions.iter().enumerate() {
        let key = mix(settings.seed, (first + probe) as u64);
        let phase = Pcg32::new(key, PHASE_STREAM).next_f32();
        for sample in 0..samples {
            let direction = fibonacci_direction(sample, samples, phase);
            paths.push(Path {
                probe,
                direction,
                throughput: Vec3::ONE,
                radiance: Vec3::ZERO,
                rng: Pcg32::new(key, sample as u64),
            });
            rays.push(TraceRay::new(
                acacia_core::engine::ray(position, direction),
                f32::INFINITY,
            ));
        }
    }
    let mut active: Vec<usize> = (0..paths.len()).collect();
    let mut hits = Vec::new();
    let mut shadows = Shadows::default();
    for vertex in 1..=settings.bounces.saturating_add(1) {
        control.checkpoint()?;
        if active.is_empty() {
            break;
        }
        hits.clear();
        hits.resize(rays.len(), None);
        backend.closest_hits(&rays, &mut hits);
        let mut next_active = Vec::with_capacity(active.len());
        let mut next_rays = Vec::with_capacity(active.len());
        shadows.clear();
        let rules = VertexRules {
            reflects: vertex <= settings.bounces,
            roulette: vertex >= ROULETTE_VERTEX,
        };
        for ((&index, ray), hit) in active.iter().zip(&rays).zip(&hits) {
            let path = &mut paths[index];
            if let Some(next) = shade(scene, path, index, ray, hit.as_ref(), rules, &mut shadows) {
                next_active.push(index);
                next_rays.push(next);
            }
        }
        shadows.resolve(backend, &mut paths);
        active = next_active;
        rays = next_rays;
    }
    control.checkpoint()?;
    let weight = 4.0 * PI / samples as f32;
    for path in &paths {
        out[path.probe].add_sample(path.direction, path.radiance, weight);
    }
    if !scene.baked_lights.is_empty() {
        bake_direct(scene, backend, positions, first, samples, settings.seed, out, control)?;
    }
    Ok(())
}

/// Project direct light from `scene.baked_lights` onto each probe's [`ShL1`],
/// testing visibility through `backend`.
#[allow(clippy::too_many_arguments)]
fn bake_direct<B: TraceBackend + ?Sized>(
    scene: &BakeScene,
    backend: &B,
    positions: &[Vec3],
    first: usize,
    samples: usize,
    seed: u64,
    out: &mut [ShL1],
    control: &BakeControl,
) -> Result<(), BakeCancelled> {
    control.checkpoint()?;
    let mut rays = Vec::new();
    let mut pending = Vec::new();
    for (probe, &position) in positions.iter().enumerate() {
        let key = mix(seed, (first + probe) as u64);
        let mut rng = Pcg32::new(key, DIRECT_STREAM);
        let offset = surface_offset(position);
        for light in &scene.baked_lights {
            let count = if light.is_extended() { samples } else { 1 };
            let weight = 1.0 / count as f32;
            for _ in 0..count {
                let u = rng.next_pair();
                if let Some(sample) = light.sample_direct(position, u) {
                    let t_max = if sample.distance.is_finite() {
                        (sample.distance - offset).max(0.0)
                    } else {
                        f32::INFINITY
                    };
                    rays.push(TraceRay::new(
                        acacia_core::engine::ray(position, sample.direction),
                        t_max,
                    ));
                    pending.push((probe, sample.direction, sample.irradiance, weight));
                }
            }
        }
    }
    if rays.is_empty() {
        return Ok(());
    }
    let mut occluded = vec![false; rays.len()];
    backend.occluded(&rays, &mut occluded);
    for (&(probe, direction, irradiance, weight), &blocked) in pending.iter().zip(&occluded) {
        if !blocked {
            out[probe].add_sample(direction, irradiance, weight);
        }
    }
    Ok(())
}

/// What a path may still do at one vertex.
#[derive(Debug, Clone, Copy)]
struct VertexRules {
    /// Whether the path reflects here: gathers light and continues.
    reflects: bool,
    /// Whether Russian roulette may end the path here.
    roulette: bool,
}

/// Add what path `index` sees at the end of `ray` and return the ray it
/// continues along, if it does.
fn shade(
    scene: &BakeScene,
    path: &mut Path,
    index: usize,
    query: &TraceRay,
    hit: Option<&Hit>,
    rules: VertexRules,
    shadows: &mut Shadows,
) -> Option<TraceRay> {
    let Some(hit) = hit else {
        path.radiance += path.throughput * scene.environment;
        return None;
    };
    let triangle = &scene.triangles()[hit.triangle as usize];
    let material = scene.material(triangle.material);
    let front = triangle.normal.dot(query.ray.direction().to_glam()) < 0.0;
    if !front && !material.two_sided {
        return None;
    }
    let normal = if front { triangle.normal } else { -triangle.normal };
    path.radiance += path.throughput * material.emission;
    let throughput = path.throughput * material.albedo;
    if !rules.reflects || throughput == Vec3::ZERO {
        return None;
    }
    let point = query.ray.get_point(hit.t);
    let offset = surface_offset(point.to_glam());
    let origin = point.to_glam() + normal * offset;
    for light in scene.lights.iter().chain(&scene.baked_lights) {
        if let Some(sample) = light.sample(point.to_glam(), normal, path.rng.next_pair()) {
            shadows.rays.push(TraceRay::new(
                acacia_core::engine::ray(origin, sample.direction),
                sample.distance - 2.0 * offset,
            ));
            shadows.pending.push((index, throughput * sample.irradiance / PI));
        }
    }
    let mut throughput = throughput;
    if rules.roulette {
        let survival = throughput.max_element().min(ROULETTE_MAX_SURVIVAL);
        if path.rng.next_f32() >= survival {
            return None;
        }
        throughput /= survival;
    }
    path.throughput = throughput;
    Some(TraceRay::new(
        acacia_core::engine::ray(origin, cosine_hemisphere(normal, path.rng.next_pair())),
        f32::INFINITY,
    ))
}

/// One vertex's shadow rays and the radiance each adds to its path when
/// nothing blocks it.
#[derive(Default)]
struct Shadows {
    rays: Vec<TraceRay>,
    pending: Vec<(usize, Vec3)>,
    occluded: Vec<bool>,
}

impl Shadows {
    fn clear(&mut self) {
        self.rays.clear();
        self.pending.clear();
    }

    fn resolve<B: TraceBackend + ?Sized>(&mut self, backend: &B, paths: &mut [Path]) {
        if self.rays.is_empty() {
            return;
        }
        self.occluded.clear();
        self.occluded.resize(self.rays.len(), false);
        backend.occluded(&self.rays, &mut self.occluded);
        for (&(index, radiance), &occluded) in self.pending.iter().zip(&self.occluded) {
            if !occluded {
                paths[index].radiance += radiance;
            }
        }
    }
}

/// How far to lift a ray's origin off the surface at `point` so it does not
/// hit that surface again: well above the rounding of a hit far from the
/// origin, and a tenth of a millimetre near it.
fn surface_offset(point: Vec3) -> f32 {
    (1e-5 * point.abs().max_element()).max(1e-4)
}

/// Direction `index` of `count` spread evenly over the sphere (spherical
/// Fibonacci), turned about z by `phase` of a turn.
pub(crate) fn fibonacci_direction(index: usize, count: usize, phase: f32) -> Vec3 {
    let z = 1.0 - (2 * index + 1) as f32 / count as f32;
    let radius = (1.0 - z * z).max(0.0).sqrt();
    let turns = (index as f64 * GOLDEN_RATIO_FRACTION + f64::from(phase)).fract() as f32;
    let (sin, cos) = (2.0 * PI * turns).sin_cos();
    Vec3::new(radius * cos, radius * sin, z)
}

#[cfg(test)]
#[path = "tests/integrator/mod.rs"]
mod tests;
