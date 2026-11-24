use super::*;

mod cache;
mod image;
mod line;
mod normalize;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

fn linear() -> GradientGeometry {
    GradientGeometry::Linear {
        angle: UiAngle::ZERO,
    }
}

fn radial() -> GradientGeometry {
    GradientGeometry::Radial {
        shape: UiRadialGradientShape::Circle,
        center: [0.5, 0.5],
    }
}

fn stop(color: [f32; 4], position: f32) -> GradientStop {
    GradientStop {
        color,
        position: Some(position),
    }
}

fn unplaced(color: [f32; 4]) -> GradientStop {
    GradientStop {
        color,
        position: None,
    }
}

fn normalize(stops: &[GradientStop]) -> NormalizedGradient {
    NormalizedGradient::normalize(linear(), stops).expect("two stops normalize")
}

#[track_caller]
fn assert_positions(gradient: &NormalizedGradient, expected: &[f32]) {
    let found: Vec<f32> = gradient.stops().iter().map(|stop| stop.position).collect();
    assert_eq!(found.len(), expected.len(), "stop count: {found:?}");
    for (found, expected) in found.iter().zip(expected) {
        assert!(
            (found - expected).abs() < 1e-5,
            "positions {:?} are not {expected:?}",
            gradient.stops()
        );
    }
}
