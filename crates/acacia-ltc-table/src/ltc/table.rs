//! Fits every entry of the 64 x 64 table. Column `a` is the perceptual
//! roughness a / 63, row `t` the view angle with sqrt(1 - cos) = t / 63.
//!
//! The fit order is the one of Heitz's reference fitter: the isotropic t = 0
//! column runs from rough to smooth, each entry starting from its rougher
//! neighbour, then every roughness row runs t = 1.. from that entry. Rows are
//! independent, so they run on threads without changing a bit of the result.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::ggx::Ggx;
use super::lobe::{Lobe, fit_error, total_variation};
use super::math::{Mat3, Vec3, mul, sin_cos};
use super::nelder_mead::{Settings, minimize};
use super::sphere::clipped_cap;

pub(super) const SIZE: usize = 64;
const MIN_ALPHA: f64 = 1e-4;
const MIN_SCALE: f64 = 1e-7;
const MOMENT_SAMPLES: usize = 128;
const ERROR_SAMPLES: usize = 32;
const VARIATION_SAMPLES: usize = 64;
/// More iterations or a tighter tolerance move the mean total variation by
/// under 1e-4 and its maximum away from grazing not at all.
const SETTINGS: Settings = Settings {
    delta: 0.05,
    tolerance: 1e-6,
    max_iterations: 300,
};

#[derive(Clone, Copy, Default)]
pub(super) struct Entry {
    /// M^-1 / M^-1[1][1]: elements (0,0), (0,2), (2,0), (2,2); the others are
    /// 0 apart from the 1 in the middle.
    pub(super) inverse: [f64; 4],
    pub(super) norm: f64,
    pub(super) fresnel: f64,
    /// The fitted parameters, which start the next entry of the row.
    pub(super) params: [f64; 3],
}

pub(super) struct Table {
    /// `entries[t * SIZE + a]`.
    pub(super) entries: Vec<Entry>,
    /// `sphere[row * SIZE + column]`, column z = 2 column / 63 - 1, row the
    /// form factor row / 63.
    pub(super) sphere: Vec<f64>,
}

pub(super) fn fit_table() -> Table {
    let mut entries = vec![Entry::default(); SIZE * SIZE];
    let mut start = [1.0, 1.0, 0.0];
    for a in (0..SIZE).rev() {
        let entry = fit_entry(a, 0, start);
        start = entry.params;
        entries[a] = entry;
    }

    let next_row = AtomicUsize::new(0);
    let rows = Mutex::new(Vec::with_capacity(SIZE));
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let a = next_row.fetch_add(1, Ordering::Relaxed);
                    if a >= SIZE {
                        break;
                    }
                    let mut row = Vec::with_capacity(SIZE - 1);
                    let mut start = entries[a].params;
                    for t in 1..SIZE {
                        let entry = fit_entry(a, t, start);
                        start = entry.params;
                        row.push(entry);
                    }
                    rows.lock()
                        .unwrap_or_else(|poison| poison.into_inner())
                        .push((a, row));
                }
            });
        }
    });
    for (a, row) in rows
        .into_inner()
        .unwrap_or_else(|poison| poison.into_inner())
    {
        for (t, entry) in (1..SIZE).zip(row) {
            entries[t * SIZE + a] = entry;
        }
    }

    let last = (SIZE - 1) as f64;
    let sphere = (0..SIZE * SIZE)
        .map(|index| {
            let z = 2.0 * (index % SIZE) as f64 / last - 1.0;
            clipped_cap(z, (index / SIZE) as f64 / last)
        })
        .collect();
    Table { entries, sphere }
}

/// The view direction of row `t`, in the xz plane.
pub(super) fn view(t: usize) -> Vec3 {
    let x = t as f64 / (SIZE - 1) as f64;
    let cos = (1.0 - x * x).max(sin_cos(1.57).1);
    [(1.0 - cos * cos).sqrt(), 0.0, cos]
}

pub(super) fn alpha(a: usize) -> f64 {
    let roughness = a as f64 / (SIZE - 1) as f64;
    (roughness * roughness).max(MIN_ALPHA)
}

/// Fits entry (`a`, `t`) from `start`, the parameters of the entry before it
/// in the fit order.
pub(super) fn fit_entry(a: usize, t: usize, start: [f64; 3]) -> Entry {
    let v = view(t);
    let ggx = Ggx { alpha: alpha(a) };
    let moments = ggx.moments(v, MOMENT_SAMPLES);
    let lobe = |basis: &Mat3, params: [f64; 3]| Lobe::new(matrix(basis, params), moments.norm);
    let (basis, params) = if t == 0 {
        // Isotropic at normal incidence: one scale, no skew.
        let basis = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let (best, _) = minimize([start[0]], &SETTINGS, |p| {
            fit_error(&lobe(&basis, [p[0], p[0], 0.0]), &ggx, v, ERROR_SAMPLES)
        });
        (basis, clamp([best[0], best[0], 0.0]))
    } else {
        let d = moments.direction;
        // Columns X = (d.z, 0, -d.x), Y, Z = d.
        let basis = [[d[2], 0.0, d[0]], [0.0, 1.0, 0.0], [-d[0], 0.0, d[2]]];
        let (best, _) = minimize(start, &SETTINGS, |p| {
            fit_error(&lobe(&basis, *p), &ggx, v, ERROR_SAMPLES)
        });
        (basis, clamp(best))
    };
    let inverse = lobe(&basis, params).inverse;
    let middle = inverse[1][1];
    Entry {
        inverse: [
            inverse[0][0] / middle,
            inverse[0][2] / middle,
            inverse[2][0] / middle,
            inverse[2][2] / middle,
        ],
        norm: moments.norm,
        fresnel: moments.fresnel,
        params,
    }
}

/// Total variation distance between the GGX lobe of entry (`a`, `t`) and the
/// LTC with `inverse` (the table's four elements) and albedo `norm`.
pub(super) fn variation(a: usize, t: usize, inverse: [f64; 4], norm: f64) -> f64 {
    let [m00, m02, m20, m22] = inverse;
    let inverse = [[m00, 0.0, m02], [0.0, 1.0, 0.0], [m20, 0.0, m22]];
    let lobe = Lobe::new(super::math::inverse(&inverse), norm);
    total_variation(&lobe, &Ggx { alpha: alpha(a) }, view(t), VARIATION_SAMPLES)
}

fn clamp(params: [f64; 3]) -> [f64; 3] {
    [
        params[0].max(MIN_SCALE),
        params[1].max(MIN_SCALE),
        params[2],
    ]
}

/// basis * [[m11, 0, m13], [0, m22, 0], [0, 0, 1]].
fn matrix(basis: &Mat3, params: [f64; 3]) -> Mat3 {
    let [m11, m22, m13] = clamp(params);
    mul(basis, &[[m11, 0.0, m13], [0.0, m22, 0.0], [0.0, 0.0, 1.0]])
}
