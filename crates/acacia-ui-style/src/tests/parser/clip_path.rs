// What a `clip-path` declaration says: the shapes it names, the values each of
// them accepts, and the ones they refuse.

/// The shape `clip-path: <value>` states, or `None` where the grammar refuses
/// the value.
fn clip_path(value: &str) -> Option<ClipPath> {
    match properties(&format!(".x {{ clip-path: {value}; }}")).pop() {
        Some(CssProperty::ClipPath(shape)) => Some(shape),
        _ => None,
    }
}

fn clip_px(value: f32) -> LengthPercentage {
    LengthPercentage::Px(value)
}

fn clip_pct(value: f32) -> LengthPercentage {
    LengthPercentage::Percent(value)
}

/// Where a shape sits when it says nothing about it.
fn clip_centre() -> BackgroundPosition {
    BackgroundPosition {
        x: BackgroundPositionAxis::Offset(clip_pct(50.0)),
        y: BackgroundPositionAxis::Offset(clip_pct(50.0)),
    }
}

#[test]
fn a_clip_path_of_none_cuts_nothing() {
    assert_eq!(clip_path("none"), Some(ClipPath::None));
    assert!(ClipPath::default().is_none());
}

/// An inset reads its edges the way `margin` does: one value for all four,
/// then two, three and four in the usual order.
#[test]
fn an_inset_reads_its_edges_the_way_margin_does() {
    assert_eq!(
        clip_path("inset(10px)"),
        Some(ClipPath::Inset {
            insets: Sides::all(clip_px(10.0)),
            radii: Corners::all([clip_px(0.0); 2]),
        })
    );

    let Some(ClipPath::Inset { insets, .. }) = clip_path("inset(1px 2px 3px 4px)") else {
        panic!("four insets are four insets");
    };
    assert_eq!(
        insets,
        Sides {
            top: clip_px(1.0),
            right: clip_px(2.0),
            bottom: clip_px(3.0),
            left: clip_px(4.0),
        }
    );

    let Some(ClipPath::Inset { insets, .. }) = clip_path("inset(10% 20%)") else {
        panic!("two insets state the two axes");
    };
    assert_eq!(insets.top, clip_pct(10.0));
    assert_eq!(insets.left, clip_pct(20.0));
}

/// The corners after `round` read like `border-radius`, so a rounded box and
/// the clip path that follows it are written the same way.
#[test]
fn an_inset_may_round_its_corners() {
    let Some(ClipPath::Inset { radii, .. }) = clip_path("inset(0px round 4px 8px)") else {
        panic!("`round` states the corners");
    };
    assert_eq!(
        radii,
        Corners {
            top_left: [clip_px(4.0); 2],
            top_right: [clip_px(8.0); 2],
            bottom_right: [clip_px(4.0); 2],
            bottom_left: [clip_px(8.0); 2],
        }
    );
}

#[test]
fn inset_radii_expand_each_axis_independently() {
    let Some(ClipPath::Inset { radii, .. }) = clip_path("inset(0 round 40% 20% / 10px 20px 30px)")
    else {
        panic!("slash separates the horizontal and vertical radii");
    };
    assert_eq!(
        radii,
        Corners {
            top_left: [clip_pct(40.0), clip_px(10.0)],
            top_right: [clip_pct(20.0), clip_px(20.0)],
            bottom_right: [clip_pct(40.0), clip_px(30.0)],
            bottom_left: [clip_pct(20.0), clip_px(20.0)],
        }
    );
    for value in [
        "inset(0 round -1px)",
        "inset(0 round 1px / -1%)",
        "inset(0 round 1px /)",
        "inset(0 round / 1px)",
        "inset(0 round 1px / 2px / 3px)",
    ] {
        assert_eq!(clip_path(value), None, "{value}");
    }
}

/// A shape that says nothing about where it sits is centred, so the one rule
/// fits every box it lands on.
#[test]
fn a_shape_that_names_no_position_sits_in_the_middle() {
    assert_eq!(
        clip_path("circle()"),
        Some(ClipPath::Circle {
            radius: ShapeRadius::ClosestSide,
            at: clip_centre(),
        })
    );
    assert_eq!(
        clip_path("ellipse()"),
        Some(ClipPath::Ellipse {
            radii: [ShapeRadius::ClosestSide; 2],
            at: clip_centre(),
        })
    );
}

#[test]
fn a_circle_takes_a_radius_and_a_place_to_sit() {
    assert_eq!(
        clip_path("circle(40% at 25% 75%)"),
        Some(ClipPath::Circle {
            radius: ShapeRadius::Length(clip_pct(40.0)),
            at: BackgroundPosition {
                x: BackgroundPositionAxis::Offset(clip_pct(25.0)),
                y: BackgroundPositionAxis::Offset(clip_pct(75.0)),
            },
        })
    );
    assert_eq!(
        clip_path("circle(farthest-side)"),
        Some(ClipPath::Circle {
            radius: ShapeRadius::FarthestSide,
            at: clip_centre(),
        })
    );
}

/// An ellipse's radii come as a pair or not at all: one radius is a circle
/// written the wrong way, and it is refused rather than guessed at.
#[test]
fn an_ellipse_takes_its_radii_as_a_pair_or_not_at_all() {
    assert_eq!(
        clip_path("ellipse(closest-side farthest-side)"),
        Some(ClipPath::Ellipse {
            radii: [ShapeRadius::ClosestSide, ShapeRadius::FarthestSide],
            at: clip_centre(),
        })
    );
    assert_eq!(clip_path("ellipse(10px)"), None);
}

/// Three points are the fewest that enclose anything, and the rule that says
/// which side of the edges is inside may be stated first.
#[test]
fn a_polygon_needs_three_points_and_may_choose_its_rule() {
    assert_eq!(
        clip_path("polygon(0% 0%, 100% 0%, 50% 100%)"),
        Some(ClipPath::Polygon {
            rule: UIFillRule::NonZero,
            points: vec![
                [clip_pct(0.0), clip_pct(0.0)],
                [clip_pct(100.0), clip_pct(0.0)],
                [clip_pct(50.0), clip_pct(100.0)],
            ],
        })
    );

    let Some(ClipPath::Polygon { rule, points }) =
        clip_path("polygon(evenodd, 0px 0px, 10px 0px, 10px 10px)")
    else {
        panic!("a fill rule may lead the points");
    };
    assert_eq!(rule, UIFillRule::EvenOdd);
    assert_eq!(points.len(), 3);

    assert_eq!(clip_path("polygon(0px 0px, 10px 10px)"), None);
}

#[test]
fn values_the_grammar_cannot_read_are_refused() {
    for value in [
        "square(10px)",
        "path('M0 0 L10 10 Z')",
        "inset()",
        "circle(-5px)",
        "circle(10px at)",
        "circle(10px) circle(10px)",
        "polygon(nonzero)",
        "polygon(0px, 10px, 20px)",
    ] {
        assert_eq!(
            clip_path(value),
            None,
            "`clip-path: {value}` should be refused"
        );
    }
}
