use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::CurveShapeInternal as _;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;

const ALL: [CurveShape; 7] = [
    CurveShape::Linear,
    CurveShape::EaseIn,
    CurveShape::EaseOut,
    CurveShape::Log,
    CurveShape::Exponential,
    CurveShape::SCurve,
    CurveShape::Constant,
];
const POSITIONS: [f64; 7] = [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0];

fn table(shape: CurveShape) -> [f64; 7] {
    match shape {
        CurveShape::Linear => POSITIONS,
        CurveShape::EaseIn => [0.0, 0.01, 0.0625, 0.25, 0.5625, 0.81, 1.0],
        CurveShape::EaseOut => [0.0, 0.19, 0.4375, 0.75, 0.9375, 0.99, 1.0],
        CurveShape::Log => [
            0.0,
            0.278753601,
            0.511883361,
            0.740362689,
            0.889301703,
            0.959041392,
            1.0,
        ],
        CurveShape::Exponential => [
            0.0,
            0.028769490,
            0.086475490,
            0.240253073,
            0.513712583,
            0.771475816,
            1.0,
        ],
        CurveShape::SCurve => [0.0, 0.028, 0.15625, 0.5, 0.84375, 0.972, 1.0],
        CurveShape::Constant => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
    }
}

fn shaped(points: Vec<(f32, f32)>, shape: CurveShape) -> Automation {
    let mut automation = Automation::new("gain", AutomationTarget::Volume, points).unwrap();
    automation.shape = shape;
    automation
}

#[test]
fn every_shape_samples_its_table() {
    for shape in ALL {
        for (t, expected) in POSITIONS.into_iter().zip(table(shape)) {
            let sampled = shape.sample(t);
            assert!(
                (sampled - expected).abs() < 1e-8,
                "{shape:?} at {t}: {sampled} against {expected}"
            );
        }
    }
}

#[test]
fn input_outside_the_range_holds_the_nearest_end() {
    for shape in ALL {
        assert_eq!(shape.sample(-3.0), 0.0, "{shape:?}");
        assert_eq!(shape.sample(4.0), 1.0, "{shape:?}");
    }
}

#[test]
fn a_shape_follows_its_table_on_rising_and_falling_segments() {
    for shape in ALL {
        let curve = shaped(vec![(0.0, 0.0), (1.0, 10.0), (3.0, -10.0)], shape);
        for (t, expected) in POSITIONS.into_iter().zip(table(shape)) {
            let rising = curve.evaluate(t as f32);
            let rising_expected = if t < 1.0 { 10.0 * expected } else { 10.0 };
            assert!(
                (f64::from(rising) - rising_expected).abs() < 1e-4,
                "{shape:?} rising at {t}: {rising} against {rising_expected}"
            );
            let falling = curve.evaluate(1.0 + 2.0 * t as f32);
            let falling_expected = 10.0 - 20.0 * expected;
            assert!(
                (f64::from(falling) - falling_expected).abs() < 1e-4,
                "{shape:?} falling at {t}: {falling} against {falling_expected}"
            );
        }
    }
}

#[test]
fn constant_holds_the_left_value_until_the_next_point() {
    let curve = shaped(vec![(0.0, 1.0), (1.0, 2.0), (2.0, 3.0)], CurveShape::Constant);
    assert_eq!(curve.evaluate(-1.0), 1.0);
    assert_eq!(curve.evaluate(0.0), 1.0);
    assert_eq!(curve.evaluate(0.999), 1.0);
    assert_eq!(curve.evaluate(1.0), 2.0);
    assert_eq!(curve.evaluate(1.999), 2.0);
    assert_eq!(curve.evaluate(2.0), 3.0);
    assert_eq!(curve.evaluate(5.0), 3.0);
}

#[test]
fn every_shape_passes_through_its_points_and_stays_monotone() {
    let points = vec![(-2.0, 4.0), (0.5, 9.0), (1.5, 9.0), (6.0, -3.0), (7.0, 1e6)];
    for shape in ALL {
        let curve = shaped(points.clone(), shape);
        for (x, y) in &points {
            assert_eq!(curve.evaluate(*x), *y, "{shape:?} at {x}");
        }
        for pair in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let mut previous = y0;
            for step in 1..=2_000 {
                let x = x0 + (x1 - x0) * step as f32 / 2_000.0;
                let value = curve.evaluate(x);
                assert!(
                    value >= y0.min(y1) && value <= y0.max(y1),
                    "{shape:?} left the segment at {x}: {value}"
                );
                if y1 >= y0 {
                    assert!(value >= previous, "{shape:?} fell at {x}");
                } else {
                    assert!(value <= previous, "{shape:?} rose at {x}");
                }
                previous = value;
            }
        }
    }
}

/// The formula `evaluate` used before shapes, kept to pin the linear output.
fn unshaped(points: &[(f32, f32)], x: f32) -> f32 {
    if x <= points[0].0 {
        return points[0].1;
    }
    if x >= points[points.len() - 1].0 {
        return points[points.len() - 1].1;
    }
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        if x < x1 {
            let t = (f64::from(x) - f64::from(x0)) / (f64::from(x1) - f64::from(x0));
            return (f64::from(y0) + (f64::from(y1) - f64::from(y0)) * t)
                .clamp(f64::from(y0.min(y1)), f64::from(y0.max(y1))) as f32;
        }
    }
    points[points.len() - 1].1
}

#[test]
fn linear_output_is_bit_identical_to_the_unshaped_formula() {
    let sets: [Vec<(f32, f32)>; 4] = [
        vec![(0.0, 0.0), (1.0, 1.0)],
        vec![(-1.0, 3.0), (0.25, -7.5), (0.75, 1e-3), (100.0, 1e6)],
        vec![(1e-6, 1.0 / 3.0), (2e-6, 2.0 / 3.0)],
        vec![(0.5, 0.5)],
    ];
    for points in sets {
        let curve = shaped(points.clone(), CurveShape::Linear);
        for step in -500..=2_500 {
            let x = step as f32 / 1_000.0;
            assert_eq!(
                curve.evaluate(x).to_bits(),
                unshaped(&points, x).to_bits(),
                "{points:?} at {x}"
            );
        }
    }
}

#[test]
fn an_event_renders_gain_along_its_shape() {
    let mut full = None;
    for shape in ALL {
        let mut h = Harness::new();
        let mut definition = event(Instrument::Single { clip: "tone".into() });
        definition.parameters = vec![continuous("gain", AudioEventParameterFlags::GLOBAL, 1.0)];
        definition.automation = vec![shaped(vec![(0.0, 0.0), (1.0, 1.0)], shape)];
        let id = h.events.create(Arc::new(definition)).unwrap();
        h.events.start(id, Quantization::Immediate).unwrap();
        h.tick();
        let unity = h.render(8)[0];
        assert!(unity > 0.0, "{shape:?}");
        let reference = *full.get_or_insert(unity);
        assert!(close(unity, reference), "{shape:?}");

        h.events.set_global_parameter("gain", 0.25).unwrap();
        h.tick();
        let quarter = h.render(8)[0];
        let expected = shape.sample(0.25) as f32;
        assert!(
            close(quarter / unity, expected),
            "{shape:?}: {} against {expected}",
            quarter / unity
        );
    }
}
