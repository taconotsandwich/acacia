//! Independent full-emitter Cartesian integration; no horizon clipping or GL nodes.
use glam::DVec3;

use super::case::{Case, Light, State};

#[derive(Clone, Copy)]
pub(super) struct Emitter {
    pub disc: bool,
    pub centre: DVec3,
    pub half_x: DVec3,
    pub half_y: DVec3,
    pub normal: DVec3,
}
impl Emitter {
    pub fn from_case(case: Case) -> Self {
        assert!(matches!(case.light, Light::Rect | Light::Disc));
        if case.horizon.is_some() {
            Self {
                disc: case.light == Light::Disc,
                centre: case.position(State::Back),
                half_x: -DVec3::Z * 0.5,
                half_y: -DVec3::Y * 0.5,
                normal: -DVec3::X,
            }
        } else {
            Self {
                disc: case.light == Light::Disc,
                centre: case.position(State::Back),
                half_x: -DVec3::X * 0.5,
                half_y: DVec3::Y * 0.5,
                normal: -DVec3::Z,
            }
        }
    }
    pub fn mean(self, receiver: DVec3, back: DVec3, ior: f64, n: u32) -> (f64, u32) {
        assert!(n >= 8 && receiver.is_finite() && back.is_normalized());
        let mut numerator = 0.0;
        let mut denominator = 0.0;
        let mut positive = 0;
        for i in 0..n {
            let u = (2.0 * f64::from(i) + 1.0) / f64::from(n) - 1.0;
            for j in 0..n {
                let v = (2.0 * f64::from(j) + 1.0) / f64::from(n) - 1.0;
                if self.disc && u * u + v * v > 1.0 {
                    continue;
                }
                let delta = self.centre + self.half_x * u + self.half_y * v - receiver;
                let distance_squared = delta.length_squared();
                assert!(distance_squared > 0.0);
                let direction = delta / distance_squared.sqrt();
                let cosine = back.dot(direction).max(0.0);
                let emitter_cosine = (-self.normal.dot(direction)).max(0.0);
                let weight = cosine * emitter_cosine / distance_squared;
                if weight > 0.0 {
                    numerator += weight * super::reference::interface(cosine.min(1.0), ior);
                    denominator += weight;
                    positive += 1;
                }
            }
        }
        if denominator == 0.0 {
            (0.0, 0)
        } else {
            (numerator / denominator, positive)
        }
    }
}

#[test]
fn finite_emitter_reference_has_backside_support_and_point_limit() {
    let receiver = DVec3::ZERO;
    for disc in [false, true] {
        let source = Emitter {
            disc,
            centre: DVec3::new(2.0, 0.0, 0.0),
            half_x: -DVec3::Z * 0.5,
            half_y: -DVec3::Y * 0.5,
            normal: -DVec3::X,
        };
        for offset in [0.0, -0.4] {
            let source = Emitter {
                centre: source.centre + DVec3::Z * offset,
                ..source
            };
            let (coarse, _) = source.mean(receiver, DVec3::Z, 1.4, 512);
            let (fine, count) = source.mean(receiver, DVec3::Z, 1.4, 1024);
            assert!(count > 1000 && fine > 0.0 && fine < 1.0);
            assert!(
                (coarse - fine).abs() < 1e-4,
                "conditioned independent boundary reference"
            );
            assert_eq!(source.mean(receiver, DVec3::Z, 1.0, 64).0, 1.0);
            assert_eq!(
                Emitter {
                    normal: -source.normal,
                    ..source
                }
                .mean(receiver, DVec3::Z, 1.4, 64),
                (0.0, 0)
            );
        }
        let point = Emitter {
            disc,
            centre: DVec3::Z * 2.0,
            half_x: DVec3::X * 0.0005,
            half_y: DVec3::Y * 0.0005,
            normal: -DVec3::Z,
        };
        let (mean, count) = point.mean(receiver, DVec3::Z, 1.4, 64);
        assert!(count > 1000);
        assert!((mean - super::reference::interface(1.0, 1.4)).abs() < 1e-12);
    }
}
