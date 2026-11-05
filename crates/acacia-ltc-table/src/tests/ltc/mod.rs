//! The checked-in table against brute-force integration in std f64 math: the
//! albedo layer against the GGX BRDF integrated over half vectors, the LTC
//! layer integrated over quads around each lobe against the BRDF over the same
//! quads, and the sphere layer against the clipped cap integrated directly.

use std::f64::consts::{FRAC_PI_2, PI};

use super::{math, table, texel, texel_bits, TEXELS, TEXEL_CHANNELS};
use sha2::{Digest as _, Sha256};

#[path = "../../../../acacia-light3d/src/lighting_lookup/ltc.rs"]
mod fitted;

type Vec3 = [f64; 3];

const LAST: f64 = 63.0;
const STEPS: usize = 256;
/// A sample of the entries the shaders read: columns from 2, under which the
/// 0.04 roughness floor never samples.
const COLUMNS: [usize; 8] = [2, 3, 12, 22, 32, 42, 52, 63];
const ROWS: [usize; 10] = [0, 9, 18, 27, 36, 44, 54, 58, 62, 63];

/// Absolute error of the albedo and its Fresnel part.
const ALBEDO_TOLERANCE: f64 = 3e-3;
/// Error of the LTC over a quad, as a fraction of the lobe's albedo, by the
/// last row of each band: NoV >= 0.5, NoV >= 0.25, and up to NoV = 0.03.
const QUAD_TOLERANCES: [(usize, f64); 3] = [(44, 0.11), (54, 0.2), (62, 0.4)];
/// Absolute error of the clipped sphere cap over its form factor.
const SPHERE_TOLERANCE: f64 = 5e-4;

fn checked_in() -> Vec<u16> {
    let channels: Vec<_> = fitted::CHANNELS
        .iter()
        .flat_map(|part| part.iter())
        .copied()
        .collect();
    assert_eq!(channels.len(), 2 * TEXELS * TEXEL_CHANNELS);
    let bytes: Vec<_> = channels
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    assert_eq!(
        Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
        "ad779ad4936d0420f9d3ee1729c5147b80c2d1e75c0e18f687c423f81cd4573f",
        "all original fitted half-float values"
    );
    channels
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn along(a: Vec3, b: Vec3, s: f64) -> Vec3 {
    [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2]]
}

fn normalize(a: Vec3) -> Vec3 {
    let length = dot(a, a).sqrt();
    [a[0] / length, a[1] / length, a[2] / length]
}

/// The view of row `t`: sqrt(1 - NoV) = t / 63, NoV no lower than cos(1.57).
fn view(t: usize) -> Vec3 {
    let x = t as f64 / LAST;
    let cos = (1.0 - x * x).max(1.57f64.cos());
    [(1.0 - cos * cos).sqrt(), 0.0, cos]
}

/// GGX alpha of column `a`: the square of the perceptual roughness a / 63.
fn alpha(a: usize) -> f64 {
    let roughness = a as f64 / LAST;
    (roughness * roughness).max(1e-4)
}

fn lambda(alpha: f64, cos: f64) -> f64 {
    let tan2 = (1.0 - cos * cos) / (cos * cos);
    0.5 * ((1.0 + alpha * alpha * tan2).sqrt() - 1.0)
}

/// Visits a grid over the half vectors h, `(u, phi)` with tan(theta_h) =
/// alpha tan(pi u / 2), with each reflected direction l above the horizon,
/// v.h, and the GGX f(v, l) cos(l) over the solid angle of l its cell covers.
fn brdf_cells(alpha: f64, v: Vec3, mut visit: impl FnMut(Vec3, f64, f64)) {
    let step = 1.0 / STEPS as f64;
    let a2 = alpha * alpha;
    for i in 0..STEPS {
        let tan_u = (FRAC_PI_2 * (i as f64 + 0.5) * step).tan();
        let tan_h = alpha * tan_u;
        let d_theta = alpha * FRAC_PI_2 * (1.0 + tan_u * tan_u) / (1.0 + tan_h * tan_h) * step;
        let (sin_h, cos_h) = tan_h.atan().sin_cos();
        let d = cos_h * cos_h * (a2 - 1.0) + 1.0;
        let distribution = a2 / (PI * d * d);
        for j in 0..STEPS {
            let (sin_phi, cos_phi) = (2.0 * PI * (j as f64 + 0.5) * step).sin_cos();
            let h = [sin_h * cos_phi, sin_h * sin_phi, cos_h];
            let vh = dot(v, h);
            let l = along([-v[0], -v[1], -v[2]], h, 2.0 * vh);
            if vh <= 0.0 || l[2] <= 0.0 {
                continue;
            }
            let g2 = 1.0 / (1.0 + lambda(alpha, v[2]) + lambda(alpha, l[2]));
            // f cos(l) = D G2 / (4 NoV), and d(omega_l) = 4 v.h d(omega_h).
            let solid_angle = sin_h * d_theta * 2.0 * PI * step;
            visit(l, vh, distribution * g2 * vh / v[2] * solid_angle);
        }
    }
}

/// Whether `l` points through the convex quad `corners`.
fn through(corners: &[Vec3; 4], l: Vec3) -> bool {
    let centre = corners
        .iter()
        .fold([0.0; 3], |sum, corner| along(sum, *corner, 1.0));
    (0..4).all(|i| {
        let edge = cross(corners[i], corners[(i + 1) % 4]);
        dot(edge, l) * dot(edge, centre) >= 0.0
    })
}

/// The cosine-weighted solid angle over pi of `polygon` clipped to z >= 0.
fn clipped_form_factor(polygon: &[Vec3]) -> f64 {
    let mut clipped = Vec::new();
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        if a[2] > 0.0 {
            clipped.push(a);
        }
        if (a[2] > 0.0) != (b[2] > 0.0) {
            let s = a[2] / (a[2] - b[2]);
            clipped.push(along(a, along(b, a, -1.0), s));
        }
    }
    let sum = (0..clipped.len())
        .map(|i| {
            let a = normalize(clipped[i]);
            let b = normalize(clipped[(i + 1) % clipped.len()]);
            let normal = cross(a, b);
            let length = dot(normal, normal).sqrt();
            if length < 1e-12 {
                return 0.0;
            }
            dot(a, b).clamp(-1.0, 1.0).acos() * normal[2] / length
        })
        .sum::<f64>();
    (sum / (2.0 * PI)).abs()
}

/// Quads one unit along the mirror direction of `v`, perpendicular to it:
/// one centred on it, three shifted by their half size so an edge runs
/// through it, and one over most of the hemisphere.
fn quads(v: Vec3, alpha: f64) -> [[Vec3; 4]; 5] {
    let mirror = [-v[0], 0.0, v[2]];
    let side = [mirror[2], 0.0, -mirror[0]];
    let up = [0.0, 1.0, 0.0];
    let half = (2.0 * alpha).clamp(0.02, 0.8);
    let quad = |centre: Vec3| {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| along(along(centre, side, x * half), up, y * half))
    };
    [
        quad(mirror),
        quad(along(mirror, side, half)),
        quad(along(mirror, side, -half)),
        quad(along(mirror, up, half)),
        [
            [-3.0, -3.0, 1.0],
            [3.0, -3.0, 1.0],
            [3.0, 3.0, 1.0],
            [-3.0, 3.0, 1.0],
        ],
    ]
}

fn sampled() -> impl Iterator<Item = (usize, usize)> {
    ROWS.into_iter()
        .flat_map(|t| COLUMNS.into_iter().map(move |a| (a, t)))
}

#[test]
fn the_albedo_layer_matches_the_ggx_brdf_integrated_over_half_vectors() {
    let bytes = checked_in();
    let mut failures = Vec::new();
    let mut worst = 0.0f64;
    for (a, t) in sampled() {
        let (mut norm, mut fresnel) = (0.0, 0.0);
        brdf_cells(alpha(a), view(t), |_, vh, weight| {
            norm += weight;
            fresnel += weight * (1.0 - vh).powi(5);
        });
        let [table_norm, table_fresnel, ..] = texel(&bytes, 1, t * 64 + a);
        let error = (table_norm - norm)
            .abs()
            .max((table_fresnel - fresnel).abs());
        worst = worst.max(error);
        if error > ALBEDO_TOLERANCE {
            failures.push(format!(
                "a {a} t {t}: table ({table_norm:.5}, {table_fresnel:.5}), \
                 integrated ({norm:.5}, {fresnel:.5})"
            ));
        }
    }
    eprintln!("albedo: worst absolute error {worst:.2e}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_ltc_layer_integrates_quads_as_the_ggx_brdf_does() {
    let bytes = checked_in();
    let mut failures = Vec::new();
    let mut worst = [0.0f64; QUAD_TOLERANCES.len()];
    for (a, t) in sampled() {
        let Some(band) = QUAD_TOLERANCES.iter().position(|(last, _)| t <= *last) else {
            continue;
        };
        let (v, alpha) = (view(t), alpha(a));
        let quads = quads(v, alpha);
        let mut norm = 0.0;
        let mut brdf = [0.0; 5];
        brdf_cells(alpha, v, |l, _, weight| {
            norm += weight;
            for (sum, quad) in brdf.iter_mut().zip(&quads) {
                if through(quad, l) {
                    *sum += weight;
                }
            }
        });
        let index = t * 64 + a;
        let [m00, m02, m20, m22] = texel(&bytes, 0, index);
        let [table_norm, ..] = texel(&bytes, 1, index);
        for (quad, brdf) in quads.iter().zip(brdf) {
            let transformed =
                quad.map(|p| [m00 * p[0] + m02 * p[2], p[1], m20 * p[0] + m22 * p[2]]);
            let ltc = table_norm * clipped_form_factor(&transformed);
            let error = (ltc - brdf).abs() / norm;
            worst[band] = worst[band].max(error);
            if error > QUAD_TOLERANCES[band].1 {
                failures.push(format!(
                    "a {a} t {t} quad {quad:?}: ltc {ltc:.5}, brdf {brdf:.5}, albedo {norm:.5}"
                ));
            }
        }
    }
    eprintln!("quads: worst error over albedo by band {worst:.4?}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The clipped form factor of a cap with form factor `form_factor` whose
/// centre has cosine `z` to the normal, over its form factor.
fn clipped_cap(z: f64, form_factor: f64) -> f64 {
    let cos_radius = (1.0 - form_factor).sqrt();
    let centre = [(1.0 - z * z).sqrt(), 0.0, z];
    let side = [z, 0.0, -centre[0]];
    let step = 1.0 / STEPS as f64;
    let mut sum = 0.0;
    for i in 0..STEPS {
        let cos = cos_radius + (1.0 - cos_radius) * (i as f64 + 0.5) * step;
        let sin = (1.0 - cos * cos).sqrt();
        for j in 0..STEPS {
            let (sin_phi, cos_phi) = (2.0 * PI * (j as f64 + 0.5) * step).sin_cos();
            let l = along(along([0.0; 3], centre, cos), side, sin * cos_phi);
            let l = along(l, [0.0, 1.0, 0.0], sin * sin_phi);
            sum += l[2].max(0.0);
        }
    }
    sum * (1.0 - cos_radius) * step * 2.0 * step / form_factor
}

#[test]
fn the_sphere_layer_matches_caps_clipped_to_the_horizon() {
    let bytes = checked_in();
    let mut failures = Vec::new();
    let mut worst = 0.0f64;
    for row in [1, 8, 21, 32, 45, 63] {
        for column in [0, 9, 18, 27, 31, 36, 45, 54, 63] {
            let z = 2.0 * column as f64 / LAST - 1.0;
            let want = clipped_cap(z, row as f64 / LAST);
            let [.., got] = texel(&bytes, 1, row * 64 + column);
            worst = worst.max((got - want).abs());
            if (got - want).abs() > SPHERE_TOLERANCE {
                failures.push(format!(
                    "z {z:.4} form factor {row}/63: table {got:.5}, integrated {want:.5}"
                ));
            }
        }
    }
    eprintln!("sphere: worst absolute error {worst:.2e}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_fitter_reproduces_the_first_entries_it_fits() {
    let bytes = checked_in();
    // Column 63 at t = 0 starts the fit; its row follows from it.
    let mut start = [1.0, 1.0, 0.0];
    for t in 0..4 {
        let entry = table::fit_entry(63, t, start);
        start = entry.params;
        let index = t * 64 + 63;
        let layer0 = index * TEXEL_CHANNELS;
        let layer1 = (TEXELS + index) * TEXEL_CHANNELS;
        assert_eq!(
            texel_bits(entry.inverse),
            bytes[layer0..layer0 + TEXEL_CHANNELS],
            "inverse of a 63 t {t}"
        );
        assert_eq!(
            texel_bits([entry.norm, entry.fresnel, 0.0, 0.0])[..2],
            bytes[layer1..layer1 + 2],
            "albedo of a 63 t {t}"
        );
    }
}

#[test]
fn the_fitter_math_agrees_with_std() {
    let mut worst = [0.0f64; 3];
    for i in 0..=20_000 {
        let x = i as f64 / 10_000.0 - 1.0;
        let (sin, cos) = math::sin_cos(10.0 * x);
        let sin_cos = (sin - (10.0 * x).sin())
            .abs()
            .max((cos - (10.0 * x).cos()).abs());
        worst[0] = worst[0].max(sin_cos);
        let y = 1000.0 * x * x * x;
        worst[1] = worst[1].max((math::atan(y) - y.atan()).abs());
        worst[2] = worst[2].max((math::acos(x) - x.acos()).abs());
    }
    assert!(
        worst.iter().all(|error| *error < 4e-15),
        "sin_cos, atan, acos errors {worst:?}"
    );
}
