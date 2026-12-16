use super::*;
use crate::dimension::Angle;
use crate::longhand_id;
use crate::property::{
    BackgroundPosition, BackgroundPositionAxis, BoxShadow, ClipPath, ColorOrCurrent, FilterList, FilterOp,
    LengthPercentage, LengthPercentageAuto, LineHeight, ShapeRadius, TextShadow,
};
use crate::transform::{Scale, TransformList, TransformOp, Translate};
use acacia_core::Color;

/// The identifier of one canonical longhand, by CSS name.
fn longhand(css_name: &str) -> UIPropertyId {
    longhand_id(css_name).expect("test names a canonical longhand")
}

fn white() -> Color {
    Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    }
}

fn black() -> Color {
    Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    }
}

/// A segment moving one longhand from `start` to `end` over a second.
fn color_val(c: Color) -> Value {
    c.to_animatable().expect("color converts to Vec4")
}

fn segment(css_name: &str, start: Value, end: Value) -> Segment {
    Segment {
        target: longhand(css_name).into(),
        start,
        end,
        duration_secs: 1.0,
        timing: Ease::Linear,
    }
}

// -- Pacing -------------------------------------------------------------

#[test]
fn linear_easing_identity() {
    assert!((Ease::Linear.evaluate(0.0)).abs() < 1e-6);
    assert!((Ease::Linear.evaluate(0.5) - 0.5).abs() < 1e-6);
    assert!((Ease::Linear.evaluate(1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn every_timing_function_runs_from_zero_to_one() {
    for timing in [Ease::CSS_EASE, Ease::EASE_IN, Ease::EASE_OUT, Ease::EASE_IN_OUT] {
        assert!((timing.evaluate(0.0)).abs() < 1e-6, "{timing:?} at 0");
        assert!((timing.evaluate(1.0) - 1.0).abs() < 1e-6, "{timing:?} at 1");
    }
}

#[test]
fn ease_in_out_midpoint_near_half() {
    // EaseInOut is symmetric, so at t=0.5 the output should be ~0.5
    let mid = Ease::EASE_IN_OUT.evaluate(0.5);
    assert!((mid - 0.5).abs() < 0.05, "EaseInOut(0.5) = {mid}");
}

#[test]
fn ease_monotonically_increasing() {
    let mut prev = 0.0;
    for i in 1..=100 {
        let t = i as f32 / 100.0;
        let v = Ease::CSS_EASE.evaluate(t);
        assert!(v >= prev - 1e-6, "Ease not monotone at t={t}: {v} < {prev}");
        prev = v;
    }
}

// -- Blending -----------------------------------------------------------

#[test]
fn interpolate_float() {
    let a = Value::Float(0.0);
    let b = Value::Float(10.0);
    assert_eq!(acacia_value::interpolate(&a, &b, 0.0), Value::Float(0.0));
    assert_eq!(acacia_value::interpolate(&a, &b, 0.5), Value::Float(5.0));
    assert_eq!(acacia_value::interpolate(&a, &b, 1.0), Value::Float(10.0));
}

#[test]
fn interpolate_color() {
    let a = color_val(black());
    let b = color_val(white());
    match acacia_value::interpolate(&a, &b, 0.5) {
        Value::Vec4(c) => {
            assert!((c.x - 0.5).abs() < 1e-6);
            assert!((c.y - 0.5).abs() < 1e-6);
            assert!((c.z - 0.5).abs() < 1e-6);
            assert!((c.w - 1.0).abs() < 1e-6);
        }
        other => panic!("expected a vec4 color representation, got {other:?}"),
    }
}

/// Two kinds cannot be blended, so `acacia_value::interpolate` steps at the midpoint.
#[test]
fn mismatched_kinds_take_the_end_value() {
    let a = Value::Float(0.0);
    let b = color_val(white());
    assert_eq!(acacia_value::interpolate(&a, &b, 0.5), b);
}

/// Keywords (`auto`, `none`, intrinsic sizing keywords) and unresolved mixed
/// `calc()` expressions do not yield a scalar/percentage animation value,
/// whereas both pixel and percentage lengths do.
#[test]
fn non_numeric_keywords_and_calc_are_not_animatable_while_percent_is() {
    let sheet = crate::parse_stylesheet(".x { width: calc(10px + 25%); padding-left: calc(10px + 25%); }")
        .expect("calc parses");
    let mut calc = None;
    let mut calc_auto = None;
    for decl in &sheet.rules[0].declarations {
        let computed = decl
            .value
            .compute(
                &crate::custom::CustomProperties::default(),
                &crate::units::Context::default(),
            )
            .expect("computes");
        match *computed.value {
            crate::property::CssProperty::Width(w) => calc_auto = Some(w),
            crate::property::CssProperty::PaddingLeft(p) => calc = Some(p),
            _ => {}
        }
    }
    let calc = calc.expect("padding-left calc");
    let calc_auto = calc_auto.expect("width calc");
    assert!(matches!(calc, LengthPercentage::Calc(_)));
    assert!(matches!(calc_auto, LengthPercentageAuto::Calc(_)));

    assert_eq!(LengthPercentageAuto::Px(4.0).to_animatable(), Some(Value::Float(4.0)));
    assert_eq!(
        LengthPercentageAuto::Percent(25.0).to_animatable(),
        Some(Value::Length(acacia_value::Length::percent(25.0)))
    );
    assert_eq!(
        LengthPercentage::Percent(50.0).to_animatable(),
        Some(Value::Length(acacia_value::Length::percent(50.0)))
    );
    assert_eq!(LengthPercentageAuto::Auto.to_animatable(), None);
    assert_eq!(LengthPercentageAuto::None.to_animatable(), None);
    assert_eq!(LengthPercentageAuto::MinContent.to_animatable(), None);
    assert_eq!(calc.to_animatable(), None);
    assert_eq!(calc_auto.to_animatable(), None);
}

// -- Segments -----------------------------------------------------------

#[test]
fn a_segment_runs_from_its_start_to_its_end_and_stops_there() {
    let moving = segment("width", Value::Float(0.0), Value::Float(100.0));
    assert_eq!(moving.value_at(0.0), Value::Float(0.0));
    assert_eq!(moving.value_at(0.25), Value::Float(25.0));
    assert_eq!(moving.value_at(1.0), Value::Float(100.0));
    // Past the end it holds the end value rather than overshooting.
    assert_eq!(moving.value_at(9.0), Value::Float(100.0));
    assert_eq!(moving.progress(9.0), 1.0);
}

/// A segment with no duration is over the instant it starts, rather than
/// dividing by zero.
#[test]
fn a_segment_with_no_duration_is_already_finished() {
    let mut instant = segment("width", Value::Float(0.0), Value::Float(100.0));
    for duration in [0.0, -0.0, -1.0, f32::NEG_INFINITY, f32::NAN] {
        instant.duration_secs = duration;
        assert_eq!(instant.progress(0.0), 1.0, "duration {duration}");
        assert_eq!(instant.value_at(0.0), Value::Float(100.0));
    }
}

#[test]
fn a_segment_with_infinite_duration_stays_at_its_start() {
    let mut endless = segment("width", Value::Float(0.0), Value::Float(100.0));
    endless.duration_secs = f32::INFINITY;
    assert_eq!(endless.progress(f32::MAX), 0.0);
    assert_eq!(endless.value_at(f32::MAX), Value::Float(0.0));
}

#[test]
fn a_segment_is_paced_by_its_own_timing_function() {
    let mut eased = segment("width", Value::Float(0.0), Value::Float(100.0));
    eased.timing = Ease::EASE_IN;
    let Value::Float(value) = eased.value_at(0.5) else {
        panic!("a length segment holds a float");
    };
    assert!(value < 50.0, "ease-in is behind linear at the midpoint");
}

// -- Sampling -----------------------------------------------------------

#[test]
fn sampling_writes_the_value_onto_the_style() {
    let mut style = ComputedStyle::default();
    let moving = segment("width", Value::Float(0.0), Value::Float(100.0));

    let sample = sample(&mut style, &moving, 0.5);

    assert_eq!(style.width, LengthPercentageAuto::Px(50.0));
    assert!(sample.running, "half a second into a second is still moving");
    assert_eq!(sample.composited, Composited::No);
}

/// The cost of a moving value is the cost its own registry row declares.
#[test]
fn a_sampled_value_costs_what_its_row_declares() {
    let mut style = ComputedStyle::default();

    let width = sample(
        &mut style,
        &segment("width", Value::Float(0.0), Value::Float(100.0)),
        0.5,
    );
    let row = registry::descriptor(longhand("width")).expect("width has a row");
    assert_eq!(width.damage, row.damage());
    assert!(width.damage.contains(UIDamage::LAYOUT));

    let color = sample(
        &mut style,
        &segment("color", color_val(black()), color_val(white())),
        0.5,
    );
    assert_eq!(color.damage, UIDamage::PAINT);
}

/// A compositor-promoted property is free while it moves: the compositor
/// scales the layer that was already painted.
#[test]
fn a_promoted_property_costs_nothing_until_it_stops() {
    let mut style = ComputedStyle::default();
    let fade = segment("opacity", Value::Float(1.0), Value::Float(0.0));

    let moving = sample(&mut style, &fade, 0.25);
    assert_eq!(moving.damage, UIDamage::NONE);
    assert_eq!(moving.composited, Composited::Multiply(0.75));
    assert!(moving.running);
    assert_eq!(style.opacity, 0.75);

    let stopped = sample(&mut style, &fade, 1.0);
    assert_eq!(stopped.composited, Composited::Done);
    assert!(stopped.damage.contains(UIDamage::PAINT));
    assert!(!stopped.running);
    assert_eq!(style.opacity, 0.0);
}

/// A longhand that does not interpolate has nothing to write, so a segment
/// naming one is over before it starts.
#[test]
fn a_segment_on_a_property_with_no_descriptor_stops_at_once() {
    let mut style = ComputedStyle::default();
    let unknown = Segment {
        target: UIPropertyId::new(60_000).into(),
        start: Value::Float(0.0),
        end: Value::Float(1.0),
        duration_secs: 1.0,
        timing: Ease::Linear,
    };

    let sample = sample(&mut style, &unknown, 0.0);

    assert!(!sample.running);
    assert_eq!(sample.damage, UIDamage::NONE);
    assert_eq!(sample.composited, Composited::No);
}

#[test]
fn percentage_lengths_and_box_geometry_interpolate_cleanly() {
    let mut style = ComputedStyle::default();
    let width_pct = segment(
        "width",
        LengthPercentageAuto::Percent(10.0).to_animatable().unwrap(),
        LengthPercentageAuto::Percent(90.0).to_animatable().unwrap(),
    );
    let res = sample(&mut style, &width_pct, 0.25);
    assert_eq!(style.width, LengthPercentageAuto::Percent(30.0));
    assert!(res.damage.contains(UIDamage::LAYOUT));

    // Zero pixel baseline interpolates smoothly toward percentage targets.
    let margin_seg = segment(
        "margin-top",
        LengthPercentageAuto::Px(0.0).to_animatable().unwrap(),
        LengthPercentageAuto::Percent(40.0).to_animatable().unwrap(),
    );
    sample(&mut style, &margin_seg, 0.5);
    assert_eq!(style.margin.top, LengthPercentageAuto::Percent(20.0));

    let border_seg = segment(
        "border-left-width",
        LengthPercentage::Px(2.0).to_animatable().unwrap(),
        LengthPercentage::Px(10.0).to_animatable().unwrap(),
    );
    sample(&mut style, &border_seg, 0.5);
    assert_eq!(style.border_width.left, LengthPercentage::Px(6.0));
}

#[test]
fn transforms_and_component_properties_interpolate_via_ops_and_matrices() {
    let mut style = ComputedStyle::default();

    // `translate`: mixed zero baseline -> percentage target.
    let translate_seg = segment(
        "translate",
        Translate::default().to_animatable().unwrap(),
        Translate {
            x: LengthPercentage::Percent(100.0),
            y: LengthPercentage::Px(40.0),
        }
        .to_animatable()
        .unwrap(),
    );
    sample(&mut style, &translate_seg, 0.5);
    assert_eq!(style.translate.x, LengthPercentage::Percent(50.0));
    assert_eq!(style.translate.y, LengthPercentage::Px(20.0));

    // `scale` and `rotate`
    let scale_seg = segment(
        "scale",
        Scale::default().to_animatable().unwrap(),
        Scale { x: 3.0, y: 1.0 }.to_animatable().unwrap(),
    );
    sample(&mut style, &scale_seg, 0.5);
    assert_eq!(style.scale, Scale { x: 2.0, y: 1.0 });

    let rotate_seg = segment(
        "rotate",
        Angle::ZERO.to_animatable().unwrap(),
        Angle::from_degrees(360.0).unwrap().to_animatable().unwrap(),
    );
    sample(&mut style, &rotate_seg, 0.5);
    assert_eq!(style.rotate, Angle::from_degrees(180.0).unwrap());

    // `transform`: matching ops preserve list + percentages.
    let list_from = TransformList::NONE.to_animatable().unwrap();
    let list_to = TransformList::new(vec![
        TransformOp::Translate(LengthPercentage::Percent(50.0), LengthPercentage::Px(100.0)),
        TransformOp::Rotate(Angle::from_degrees(180.0).unwrap()),
    ])
    .to_animatable()
    .unwrap();
    sample(&mut style, &segment("transform", list_from, list_to), 0.5);
    assert_eq!(
        style.transform.ops(),
        &[
            TransformOp::Translate(LengthPercentage::Percent(25.0), LengthPercentage::Px(50.0)),
            TransformOp::Rotate(Angle::from_degrees(90.0).unwrap()),
        ]
    );

    // `transform`: mismatched lists decompose via `Transform::interpolate`.
    let mismatch_a = TransformList::new(vec![TransformOp::Translate(
        LengthPercentage::Px(10.0),
        LengthPercentage::Px(0.0),
    )])
    .to_animatable()
    .unwrap();
    let mismatch_b = TransformList::new(vec![
        TransformOp::Rotate(Angle::from_degrees(90.0).unwrap()),
        TransformOp::Scale(2.0, 2.0),
    ])
    .to_animatable()
    .unwrap();
    sample(&mut style, &segment("transform", mismatch_a, mismatch_b), 0.5);
    let [TransformOp::Matrix3d(matrix)] = style.transform.ops() else {
        panic!("expected decomposed Matrix3d, got {:?}", style.transform.ops());
    };
    assert!((matrix[12] - 5.0).abs() < 1e-4, "interpolated tx = {}", matrix[12]);
}

#[test]
fn a_perspective_blends_its_distance_only_when_both_ends_have_one() {
    let mut style = ComputedStyle::default();
    let perspective = |distance| {
        TransformList::new(vec![TransformOp::Perspective(distance)])
            .to_animatable()
            .unwrap()
    };

    // Two distances blend through their reciprocals: 1/200 and 1/100 meet
    // half way at 3/400.
    sample(
        &mut style,
        &segment("transform", perspective(200.0), perspective(100.0)),
        0.5,
    );
    let [TransformOp::Perspective(distance)] = style.transform.ops() else {
        panic!("expected a blended perspective, got {:?}", style.transform.ops());
    };
    assert!((distance - 400.0 / 3.0).abs() < 1e-3, "distance = {distance}");

    // `perspective(0)` has no reciprocal and draws as `perspective(1px)`, so
    // at either end it makes the two ends blend as matrices instead.
    let expected = -(1.0 + 1.0 / 100.0) / 2.0;
    for (from, to) in [(0.0, 100.0), (100.0, 0.0)] {
        sample(
            &mut style,
            &segment("transform", perspective(from), perspective(to)),
            0.5,
        );
        let [TransformOp::Matrix3d(matrix)] = style.transform.ops() else {
            panic!(
                "{from} to {to}: expected a decomposed Matrix3d, got {:?}",
                style.transform.ops()
            );
        };
        let depth = matrix[11] / matrix[15];
        assert!(
            (depth - expected).abs() < 1e-4,
            "{from} to {to}: perspective entry = {depth}"
        );
    }
}

#[test]
fn filters_shadows_positions_and_clip_path_interpolate() {
    let mut style = ComputedStyle::default();

    // Filters pad shorter lists with CSS filter identities.
    let filter_a = FilterList::new(vec![FilterOp::Blur(2.0)]).to_animatable().unwrap();
    let filter_b = FilterList::new(vec![FilterOp::Blur(10.0), FilterOp::Brightness(2.0)])
        .to_animatable()
        .unwrap();
    sample(&mut style, &segment("filter", filter_a, filter_b), 0.5);
    assert_eq!(style.filter.ops(), &[FilterOp::Blur(6.0), FilterOp::Brightness(1.5)]);

    // Mismatched filter ops fall back discretely at the midpoint.
    let mismatch_fa = FilterList::new(vec![FilterOp::Blur(2.0)]).to_animatable().unwrap();
    let mismatch_fb = FilterList::new(vec![FilterOp::Sepia(1.0)]).to_animatable().unwrap();
    assert_eq!(
        segment("filter", mismatch_fa.clone(), mismatch_fb.clone()).value_at(0.25),
        mismatch_fa
    );
    assert_eq!(
        segment("filter", mismatch_fa, mismatch_fb.clone()).value_at(0.75),
        mismatch_fb
    );

    // Shadows pad and blend components cleanly.
    let box_a: Vec<BoxShadow> = Vec::new();
    let box_b = vec![BoxShadow {
        offset_x: 4.0,
        offset_y: 8.0,
        blur_radius: 12.0,
        spread_radius: 2.0,
        color: ColorOrCurrent::Color(Color::new(1.0, 0.0, 0.0, 1.0)),
        inset: false,
    }];
    sample(
        &mut style,
        &segment(
            "box-shadow",
            box_a.to_animatable().unwrap(),
            box_b.to_animatable().unwrap(),
        ),
        0.5,
    );
    assert_eq!(
        style.box_shadow,
        vec![BoxShadow {
            offset_x: 2.0,
            offset_y: 4.0,
            blur_radius: 6.0,
            spread_radius: 1.0,
            color: ColorOrCurrent::Color(Color::new(0.5, 0.0, 0.0, 0.5)),
            inset: false,
        }]
    );

    // TextShadow and BackgroundPosition and LineHeight and ClipPath
    sample(
        &mut style,
        &segment(
            "text-shadow",
            TextShadow::None.to_animatable().unwrap(),
            TextShadow::Offset {
                x: 6.0,
                y: 8.0,
                blur: 4.0,
                color: ColorOrCurrent::Color(Color::new(0.0, 1.0, 0.0, 1.0)),
            }
            .to_animatable()
            .unwrap(),
        ),
        0.5,
    );
    assert_eq!(
        style.text_shadow,
        TextShadow::Offset {
            x: 3.0,
            y: 4.0,
            blur: 2.0,
            color: ColorOrCurrent::Color(Color::new(0.0, 0.5, 0.0, 0.5)),
        }
    );

    let bg_a = BackgroundPosition {
        x: BackgroundPositionAxis::Start(LengthPercentage::Px(0.0)),
        y: BackgroundPositionAxis::End(LengthPercentage::Percent(0.0)),
    }
    .to_animatable()
    .unwrap();
    let bg_b = BackgroundPosition::CENTER.to_animatable().unwrap();
    sample(&mut style, &segment("background-position", bg_a, bg_b), 0.5);
    assert_eq!(
        style.background_position,
        vec![BackgroundPosition {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(25.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(75.0)),
        }]
    );

    // Multi-layer background-position animates layer-by-layer when lengths match.
    let multi_a = vec![
        BackgroundPosition::CENTER,
        BackgroundPosition {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Px(0.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Px(10.0)),
        },
    ]
    .to_animatable()
    .unwrap();
    let multi_b = vec![
        BackgroundPosition::default(),
        BackgroundPosition {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Px(40.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Px(30.0)),
        },
    ]
    .to_animatable()
    .unwrap();
    sample(&mut style, &segment("background-position", multi_a, multi_b), 0.5);
    assert_eq!(
        style.background_position,
        vec![
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(25.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(25.0)),
            },
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Px(20.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Px(20.0)),
            },
        ]
    );

    let lh_seg = segment(
        "line-height",
        LineHeight::Number(1.0).to_animatable().unwrap(),
        LineHeight::Number(2.0).to_animatable().unwrap(),
    );
    sample(&mut style, &lh_seg, 0.5);
    assert_eq!(style.line_height, LineHeight::Number(1.5));

    let clip_a = ClipPath::Circle {
        radius: ShapeRadius::Length(LengthPercentage::Percent(10.0)),
        at: BackgroundPosition::CENTER,
    }
    .to_animatable()
    .unwrap();
    let clip_b = ClipPath::Circle {
        radius: ShapeRadius::Length(LengthPercentage::Percent(50.0)),
        at: BackgroundPosition::CENTER,
    }
    .to_animatable()
    .unwrap();
    sample(&mut style, &segment("clip-path", clip_a, clip_b), 0.5);
    assert_eq!(
        style.clip_path,
        ClipPath::Circle {
            radius: ShapeRadius::Length(LengthPercentage::Percent(30.0)),
            at: BackgroundPosition::CENTER,
        }
    );
}

#[test]
fn clip_path_polygon_interpolates_matching_points() {
    let mut style = ComputedStyle::default();
    let poly_a = ClipPath::Polygon {
        rule: acacia_ui_api::UIFillRule::EvenOdd,
        points: vec![
            [LengthPercentage::Px(0.0), LengthPercentage::Px(0.0)],
            [LengthPercentage::Percent(100.0), LengthPercentage::Px(0.0)],
            [LengthPercentage::Percent(50.0), LengthPercentage::Percent(100.0)],
        ],
    }
    .to_animatable()
    .unwrap();
    let poly_b = ClipPath::Polygon {
        rule: acacia_ui_api::UIFillRule::EvenOdd,
        points: vec![
            [LengthPercentage::Px(20.0), LengthPercentage::Px(40.0)],
            [LengthPercentage::Percent(60.0), LengthPercentage::Px(20.0)],
            [LengthPercentage::Percent(10.0), LengthPercentage::Percent(40.0)],
        ],
    }
    .to_animatable()
    .unwrap();
    sample(&mut style, &segment("clip-path", poly_a, poly_b), 0.5);
    assert_eq!(
        style.clip_path,
        ClipPath::Polygon {
            rule: acacia_ui_api::UIFillRule::EvenOdd,
            points: vec![
                [LengthPercentage::Px(10.0), LengthPercentage::Px(20.0)],
                [LengthPercentage::Percent(80.0), LengthPercentage::Px(10.0)],
                [LengthPercentage::Percent(30.0), LengthPercentage::Percent(70.0)],
            ],
        }
    );
}
