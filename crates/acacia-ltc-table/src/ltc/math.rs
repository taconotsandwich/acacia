//! Vector and scalar math for the LTC fitter in f64, built from `+ - * /` and
//! `sqrt` only. Those are correctly rounded IEEE operations and Rust never
//! fuses them, so the table comes out bit-identical on every platform; the
//! platform's own `sin` or `atan` would not promise that.

pub(super) type Vec3 = [f64; 3];
/// Row-major: `m[row][column]`.
pub(super) type Mat3 = [[f64; 3]; 3];

pub(super) const PI: f64 = std::f64::consts::PI;
const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;

// (2k)(2k + 1) and (2k - 1)(2k) for the Taylor series of sin and cos; the
// last terms are below 1e-16 on the reduced range [-pi/4, pi/4].
const SIN_DENOMINATORS: [f64; 8] = [6.0, 20.0, 42.0, 72.0, 110.0, 156.0, 210.0, 272.0];
const COS_DENOMINATORS: [f64; 9] = [2.0, 12.0, 30.0, 56.0, 90.0, 132.0, 182.0, 240.0, 306.0];

pub(super) fn sin_cos(x: f64) -> (f64, f64) {
    let quadrant = (x / HALF_PI).round();
    let r = x - quadrant * HALF_PI;
    let r2 = r * r;
    let sin = r * SIN_DENOMINATORS
        .iter()
        .rev()
        .fold(1.0, |term, d| 1.0 - r2 / d * term);
    let cos = COS_DENOMINATORS
        .iter()
        .rev()
        .fold(1.0, |term, d| 1.0 - r2 / d * term);
    match (quadrant as i64).rem_euclid(4) {
        0 => (sin, cos),
        1 => (cos, -sin),
        2 => (-sin, -cos),
        _ => (-cos, sin),
    }
}

pub(super) fn atan(x: f64) -> f64 {
    if x < 0.0 {
        return -atan(-x);
    }
    if x > 1.0 {
        return HALF_PI - atan(1.0 / x);
    }
    // Three half-angle steps, tan(a / 2) = tan(a) / (1 + sec(a)), bring the
    // argument under tan(pi / 32), where the series below reaches 1e-19.
    let mut t = x;
    for _ in 0..3 {
        t /= 1.0 + (1.0 + t * t).sqrt();
    }
    let t2 = t * t;
    let series = (0..9)
        .rev()
        .fold(0.0, |sum, k| 1.0 / f64::from(2 * k + 1) - t2 * sum);
    8.0 * t * series
}

pub(super) fn acos(x: f64) -> f64 {
    if x <= -1.0 {
        return PI;
    }
    if x >= 1.0 {
        return 0.0;
    }
    2.0 * atan(((1.0 - x) / (1.0 + x)).sqrt())
}

pub(super) fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(super) fn scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(super) fn length(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

pub(super) fn normalize(a: Vec3) -> Vec3 {
    scale(a, 1.0 / length(a))
}

pub(super) fn mul_vec(m: &Mat3, v: Vec3) -> Vec3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}

pub(super) fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

pub(super) fn determinant(m: &Mat3) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

pub(super) fn inverse(m: &Mat3) -> Mat3 {
    let inv_det = 1.0 / determinant(m);
    let cofactor = |r0: usize, r1: usize, c0: usize, c1: usize| {
        (m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]) * inv_det
    };
    [
        [
            cofactor(1, 2, 1, 2),
            -cofactor(0, 2, 1, 2),
            cofactor(0, 1, 1, 2),
        ],
        [
            -cofactor(1, 2, 0, 2),
            cofactor(0, 2, 0, 2),
            -cofactor(0, 1, 0, 2),
        ],
        [
            cofactor(1, 2, 0, 1),
            -cofactor(0, 2, 0, 1),
            cofactor(0, 1, 0, 1),
        ],
    ]
}
