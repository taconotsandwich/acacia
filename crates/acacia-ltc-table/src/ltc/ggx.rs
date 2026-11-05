//! The GGX lobe the table fits: GGX normal distribution with height-correlated
//! Smith masking-shadowing and no Fresnel term, in a tangent frame whose z axis
//! is the surface normal.

use super::math::{add, dot, length, normalize, scale, sin_cos, Vec3, PI};

pub(super) struct Ggx {
    pub(super) alpha: f64,
}

pub(super) struct Eval {
    /// BRDF times the cosine of `l`; zero below the horizon.
    pub(super) value: f64,
    /// Density of `Ggx::sample` producing `l`, per solid angle.
    pub(super) pdf: f64,
}

/// What a 2D grid over the visible normals gives for one view: the
/// directional albedo, its Schlick Fresnel part and the lobe's mean direction.
pub(super) struct Moments {
    pub(super) norm: f64,
    pub(super) fresnel: f64,
    pub(super) direction: Vec3,
}

impl Ggx {
    fn lambda(&self, cos: f64) -> f64 {
        let cos2 = cos * cos;
        let tan2 = (1.0 - cos2) / cos2;
        0.5 * ((1.0 + self.alpha * self.alpha * tan2).sqrt() - 1.0)
    }

    fn distribution(&self, cos: f64) -> f64 {
        let a2 = self.alpha * self.alpha;
        let d = cos * cos * (a2 - 1.0) + 1.0;
        a2 / (PI * d * d)
    }

    pub(super) fn eval(&self, v: Vec3, l: Vec3) -> Eval {
        let sum = add(v, l);
        let sum_length = length(sum);
        if sum_length <= 1e-12 {
            return Eval {
                value: 0.0,
                pdf: 0.0,
            };
        }
        let h = scale(sum, 1.0 / sum_length);
        if h[2] <= 0.0 {
            return Eval {
                value: 0.0,
                pdf: 0.0,
            };
        }
        let d = self.distribution(h[2]);
        let pdf = d * h[2] / (4.0 * dot(v, h));
        if l[2] <= 0.0 {
            return Eval { value: 0.0, pdf };
        }
        let g2 = 1.0 / (1.0 + self.lambda(v[2]) + self.lambda(l[2]));
        Eval {
            value: d * g2 / (4.0 * v[2]),
            pdf,
        }
    }

    /// Reflects `v` about a half vector drawn with density D(h) cos(h).
    pub(super) fn sample(&self, v: Vec3, u1: f64, u2: f64) -> Vec3 {
        let (sin_phi, cos_phi) = sin_cos(2.0 * PI * u1);
        let r = self.alpha * (u2 / (1.0 - u2)).sqrt();
        let h = normalize([r * cos_phi, r * sin_phi, 1.0]);
        add(scale(h, 2.0 * dot(v, h)), scale(v, -1.0))
    }

    /// Reflects `v` about a visible normal (Heitz 2018, "Sampling the GGX
    /// distribution of visible normals"), drawn with density
    /// G1(v) max(0, v.h) D(h) / v.z, which leaves l with the weight
    /// f cos(l) / pdf = G2 / G1(v): at most 1, even at grazing views.
    fn sample_visible(&self, v: Vec3, u1: f64, u2: f64) -> Vec3 {
        let alpha = self.alpha;
        let stretched = normalize([alpha * v[0], alpha * v[1], v[2]]);
        let across = stretched[0] * stretched[0] + stretched[1] * stretched[1];
        let t1 = if across > 0.0 {
            scale([-stretched[1], stretched[0], 0.0], 1.0 / across.sqrt())
        } else {
            [1.0, 0.0, 0.0]
        };
        // stretched x t1.
        let t2 = [
            -stretched[2] * t1[1],
            stretched[2] * t1[0],
            stretched[0] * t1[1] - stretched[1] * t1[0],
        ];
        let r = u1.sqrt();
        let (sin_phi, cos_phi) = sin_cos(2.0 * PI * u2);
        let p1 = r * cos_phi;
        let s = 0.5 * (1.0 + stretched[2]);
        let p2 = (1.0 - s) * (1.0 - p1 * p1).sqrt() + s * r * sin_phi;
        let up = (1.0 - p1 * p1 - p2 * p2).max(0.0).sqrt();
        let normal = add(add(scale(t1, p1), scale(t2, p2)), scale(stretched, up));
        let h = normalize([alpha * normal[0], alpha * normal[1], normal[2].max(0.0)]);
        add(scale(h, 2.0 * dot(v, h)), scale(v, -1.0))
    }

    pub(super) fn moments(&self, v: Vec3, samples: usize) -> Moments {
        let view_lambda = self.lambda(v[2]);
        let mut norm = 0.0;
        let mut fresnel = 0.0;
        let mut direction = [0.0; 3];
        for (u1, u2) in grid(samples) {
            let l = self.sample_visible(v, u1, u2);
            if l[2] <= 0.0 {
                continue;
            }
            let weight = (1.0 + view_lambda) / (1.0 + view_lambda + self.lambda(l[2]));
            let x = 1.0 - dot(v, normalize(add(v, l)));
            let x2 = x * x;
            norm += weight;
            fresnel += weight * x2 * x2 * x;
            direction = add(direction, scale(l, weight));
        }
        let count = (samples * samples) as f64;
        direction[1] = 0.0;
        Moments {
            norm: norm / count,
            fresnel: fresnel / count,
            direction: normalize(direction),
        }
    }
}

/// Cell centres of an n x n grid over the unit square, in a fixed order.
pub(super) fn grid(n: usize) -> impl Iterator<Item = (f64, f64)> {
    let size = n as f64;
    (0..n)
        .flat_map(move |i| (0..n).map(move |j| ((i as f64 + 0.5) / size, (j as f64 + 0.5) / size)))
}
