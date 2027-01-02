//! Where a surface is over a point, and how far that answer can be off.
//!
//! A query evaluates only the cascades the CPU carries, so its answer is
//! the same whatever the render quality. What it leaves out, the shorter
//! waves and the error of interpolating between grid points, is bounded
//! from the spectrum and reported with every sample.

use std::sync::OnceLock;

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector2, Vector3};
use glam::{Vec2, Vec3};

use crate::cascade::{OCEAN_CASCADES, PHYSICAL_CASCADE_COUNT, WaveCascade};
use crate::field::{WaveField, WaveFrame};
use crate::spectrum::WaveSpectrum;

/// Rounds of the search for the rest position a point's water came from.
/// Each round shrinks the miss by the surface's horizontal stretch, well
/// under one wherever the surface does not fold.
const INVERSION_ROUNDS: usize = 8;

/// Standard deviations of height a bound spans.
const BOUND_DEVIATIONS: f32 = 3.0;

/// The surface over one point.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct WaterSample {
    /// World height of the surface, m.
    pub height: f32,
    /// Unit normal of the surface, facing up out of the water.
    pub normal: Vector3,
    /// How far the drawn surface can be from [`height`](Self::height), m,
    /// at three standard deviations: the waves the query leaves out, the
    /// error of interpolating the waves it keeps, and any miss of the
    /// search for the water under the point.
    pub error_bound: f32,
}

/// The waves the CPU evaluates for one surface, at one moment.
///
/// Moving them only sets the moment: the surface is evaluated by the first
/// sample that asks for it there, so waves nobody asks about cost nothing.
#[derive(Debug, Clone)]
pub struct SurfaceWaves {
    field: WaveField,
    /// The surface at `time`, empty until a sample asks for it.
    frame: OnceLock<WaveFrame>,
    time: f64,
    /// The height bound that holds everywhere, from the spectrum alone.
    model_error: f32,
    /// Half a grid step of the finest evaluated cascade, m: the spacing of
    /// the differences a normal is taken from.
    normal_step: f32,
}

impl SurfaceWaves {
    /// The waves `spectrum` raises across the cascades the CPU carries,
    /// drawn from `seed`, at time zero.
    pub fn new(spectrum: &WaveSpectrum, choppiness: f32, seed: u64) -> Self {
        let cascades = &OCEAN_CASCADES[..PHYSICAL_CASCADE_COUNT];
        let field = WaveField::new(spectrum, cascades, choppiness, seed);
        let resolution = field.resolution() as f32;
        let finest = cascades[cascades.len() - 1];
        Self {
            model_error: model_error(spectrum, cascades, resolution),
            normal_step: 0.5 * finest.patch_size / resolution,
            field,
            frame: OnceLock::new(),
            time: 0.0,
        }
    }

    /// The moment the waves are at, s.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Move the waves to `time` s.
    pub fn advance_to(&mut self, time: f64) {
        if time != self.time {
            self.frame = OnceLock::new();
            self.time = time;
        }
    }

    fn frame(&self) -> &WaveFrame {
        self.frame.get_or_init(|| self.field.evaluate(self.time))
    }

    /// The bound every sample's [`WaterSample::error_bound`] starts from, m.
    pub fn model_error(&self) -> f32 {
        self.model_error
    }

    /// The surface over `position` `(x, z)` m, for a surface at rest at
    /// world height `rest_height` m.
    ///
    /// The waves carry water sideways as well as up, so the water over a
    /// point rests somewhere else; the sample searches for that rest
    /// position first and reports the surface it rises to.
    pub fn sample(&self, rest_height: f32, position: Vector2) -> WaterSample {
        let frame = self.frame();
        let rest = rest_position(frame, position.to_glam());
        let displaced = |at: Vec2| {
            let offset = frame.displacement(at);
            Vec3::new(at.x + offset.x, rest_height + offset.y, at.y + offset.z)
        };
        let surface = displaced(rest);
        let step_x = Vec2::new(self.normal_step, 0.0);
        let step_z = Vec2::new(0.0, self.normal_step);
        let along_x = displaced(rest + step_x) - displaced(rest - step_x);
        let along_z = displaced(rest + step_z) - displaced(rest - step_z);
        let normal = along_z.cross(along_x).try_normalize().unwrap_or(Vec3::Y);

        let miss = (Vec2::new(surface.x, surface.z) - position.to_glam()).length();
        let slope = (1.0 - normal.y * normal.y).max(0.0).sqrt() / normal.y.max(1.0e-3);
        WaterSample {
            height: surface.y,
            normal: normal.to_script(),
            error_bound: self.model_error + miss * slope,
        }
    }
}

/// The rest position whose water the waves of `frame` carry to `position`:
/// the fixed point of `rest = position - sideways(rest)`.
fn rest_position(frame: &WaveFrame, position: Vec2) -> Vec2 {
    let mut rest = position;
    for _ in 0..INVERSION_ROUNDS {
        let offset = frame.displacement(rest);
        rest = position - Vec2::new(offset.x, offset.z);
    }
    rest
}

/// The height bound of evaluating `cascades` at `resolution` samples per
/// side: the height deviation of every wave past the last cascade, plus,
/// per cascade, the deviation of its bilinear interpolation error. Between
/// grid points `h` apart, interpolation misses a wave of wave number `k` by
/// at most `(k h)^2 / 8` of its amplitude.
fn model_error(spectrum: &WaveSpectrum, cascades: &[WaveCascade], resolution: f32) -> f32 {
    let cutoff = cascades[cascades.len() - 1].max_wavenumber;
    let left_out = spectrum.height_variance(cutoff, f32::INFINITY).sqrt();
    let interpolation: f32 = cascades
        .iter()
        .map(|cascade| {
            let step = cascade.patch_size / resolution;
            let miss = |k: f32| ((k * step).powi(2) / 8.0).powi(2);
            spectrum
                .weighted_height_variance(cascade.min_wavenumber, cascade.max_wavenumber, miss)
                .sqrt()
        })
        .sum();
    BOUND_DEVIATIONS * (left_out + interpolation)
}

#[cfg(test)]
#[path = "tests/sample/mod.rs"]
mod tests;
