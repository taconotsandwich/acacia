//! What a light adds to the wall at the probed pixels, checked against
//! what a reference wants there, with the worst each light and finish did
//! kept for the report.

use std::collections::HashMap;

use glam::{DVec3, Vec3};

use super::probe::Frame;
use super::scene::Config;

/// The wall's pixels the tests check along each axis.
const PROBES: u32 = 16;

/// The most failures a test lists.
const SHOWN: usize = 24;

/// The pixels the tests check in a `width` x `height` frame.
pub(super) fn probes(width: u32, height: u32) -> impl Iterator<Item = (u32, u32)> {
    let (step_x, step_y) = (width / PROBES, height / PROBES);
    (0..PROBES).flat_map(move |j| (0..PROBES).map(move |i| (i * step_x, j * step_y)))
}

/// The light `lit` shows that `unlit` does not, in nits.
pub(super) fn direct(lit: &Frame, unlit: &Frame, x: u32, y: u32) -> Vec3 {
    (lit.pixel(x, y) - unlit.pixel(x, y)) / lit.pre_exposure
}

/// How far the GPU may stray from the reference: `relative` of what the
/// reference wants at the pixel, plus `of_peak` of the brightest the light
/// makes the wall, plus `floor` nits for the half-float `hdr`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Allowance {
    pub(super) relative: f64,
    pub(super) of_peak: f64,
    pub(super) floor: f64,
}

/// The worst a light and finish did over the configurations.
#[derive(Default)]
struct Worst {
    /// The largest error over its allowance.
    ratio: f64,
    /// The largest error relative to what the reference wants, where it
    /// wants more than a tenth of its peak.
    relative: f64,
    /// Where the ratio peaked, for the report.
    at: String,
}

/// Every light and finish checked so far, and the first failures.
#[derive(Default)]
pub(super) struct Tally {
    worst: HashMap<(&'static str, &'static str), Worst>,
    failures: Vec<String>,
}

impl Tally {
    /// Checks what a light adds to the wall in a finish, `subject` naming
    /// both, the difference between `lit` and `unlit` drawn with `config`,
    /// against `want` at each of the probed pixels.
    pub(super) fn check(
        &mut self,
        subject: (&'static str, &'static str),
        config: Config,
        lit: &Frame,
        unlit: &Frame,
        want: &[DVec3],
        allowance: Allowance,
    ) {
        let peak = want
            .iter()
            .map(|want| want.max_element())
            .fold(0.0, f64::max);
        let (light, finish) = subject;
        let worst = self.worst.entry(subject).or_default();
        for ((x, y), want) in probes(lit.width, lit.height).zip(want) {
            let got = direct(lit, unlit, x, y).as_dvec3();
            for channel in 0..3 {
                let (got, want) = (got[channel], want[channel]);
                let error = (got - want).abs();
                let allowed =
                    allowance.relative * want + allowance.of_peak * peak + allowance.floor;
                let ratio = error / allowed;
                if want > 0.1 * peak {
                    worst.relative = worst.relative.max(error / want);
                }
                let at = format!(
                    "{config}, pixel ({x}, {y}) channel {channel}: \
                     got {got:.4}, want {want:.4}, peak {peak:.3}"
                );
                if ratio > worst.ratio {
                    worst.ratio = ratio;
                    worst.at = at.clone();
                }
                if ratio > 1.0 && self.failures.len() < SHOWN {
                    self.failures.push(format!("{light} on {finish}, {at}"));
                }
            }
        }
    }

    /// Records a failure the comparison does not cover.
    pub(super) fn fail(&mut self, failure: String) {
        if self.failures.len() < SHOWN {
            self.failures.push(failure);
        }
    }

    /// Prints the worst each light and finish did, then fails the test if
    /// any pixel strayed past its allowance.
    pub(super) fn conclude(self) {
        let mut report = self.worst.into_iter().collect::<Vec<_>>();
        report.sort_by_key(|((light, finish), _)| (*light, *finish));
        for ((light, finish), worst) in &report {
            println!(
                "{light} on {finish}: worst {:.3} of the allowance, worst relative error {:.4} \
                 above a tenth of the peak, at {}",
                worst.ratio, worst.relative, worst.at
            );
        }
        assert!(self.failures.is_empty(), "{}", self.failures.join("\n"));
    }
}
