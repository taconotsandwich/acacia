use super::*;

/// The geometry of a linear gradient at `degrees`, measured as CSS measures it.
fn at_angle(degrees: f32) -> GradientGeometry {
    GradientGeometry::Linear {
        angle: UiAngle::radians(degrees.to_radians()),
    }
}

fn radial_at(shape: UiRadialGradientShape, center: [f32; 2]) -> GradientGeometry {
    GradientGeometry::Radial { shape, center }
}

#[track_caller]
fn assert_close(actual: [f32; 2], expected: [f32; 2], what: &str) {
    let apart = (actual[0] - expected[0])
        .abs()
        .max((actual[1] - expected[1]).abs());
    assert!(apart < 1e-3, "{what}: {actual:?} is not {expected:?}");
}

/// Zero points up and the angle turns clockwise, so the line always runs from
/// the far side towards the side it names, through the centre of the box.
#[test]
fn a_linear_colour_line_runs_through_the_centre_towards_the_angle() {
    let up = at_angle(0.0).line([100.0, 60.0]);
    assert_close(up.origin, [50.0, 60.0], "`to top` starts at the bottom");
    assert_close(up.extent, [0.0, -60.0], "and ends at the top");

    let down = at_angle(180.0).line([100.0, 60.0]);
    assert_close(down.origin, [50.0, 0.0], "`to bottom` starts at the top");
    assert_close(down.extent, [0.0, 60.0], "and ends at the bottom");

    let right = at_angle(90.0).line([100.0, 60.0]);
    assert_close(right.origin, [0.0, 30.0], "`to right` starts at the left");
    assert_close(right.extent, [100.0, 0.0], "and ends at the right");
}

/// A diagonal line is longer than either side of the box, because it has to
/// reach the corners: the last stop lands on the corner it points at rather
/// than somewhere inside it.
#[test]
fn a_diagonal_line_reaches_the_corner_it_points_at() {
    let line = at_angle(45.0).line([100.0, 100.0]);
    assert_close(line.origin, [0.0, 100.0], "from the bottom-left corner");
    assert_close(line.extent, [100.0, -100.0], "to the top-right one");

    let length = at_angle(45.0).line_length([100.0, 100.0]);
    assert!(
        (length - 100.0 * std::f32::consts::SQRT_2).abs() < 1e-3,
        "a 45 degree line across a square is its diagonal, not {length}"
    );
    assert!(
        (at_angle(0.0).line_length([100.0, 60.0]) - 60.0).abs() < 1e-3,
        "an upright line is as long as the box is tall"
    );
}

/// Both radial shapes end at the farthest corner. A circle simply reaches it;
/// an ellipse keeps the proportions of the farthest sides and is scaled out
/// until it meets it, which is the same `sqrt(2)` in every box.
#[test]
fn a_radial_gradient_ends_at_the_farthest_corner() {
    let circle = radial_at(UiRadialGradientShape::Circle, [0.5, 0.5]).line([80.0, 60.0]);
    assert_close(circle.origin, [40.0, 30.0], "centred");
    assert_close(circle.extent, [50.0, 50.0], "one radius to the corner");

    let ellipse = radial_at(UiRadialGradientShape::Ellipse, [0.5, 0.5]).line([80.0, 60.0]);
    assert_close(ellipse.origin, [40.0, 30.0], "centred");
    assert_close(
        ellipse.extent,
        [
            40.0 * std::f32::consts::SQRT_2,
            30.0 * std::f32::consts::SQRT_2,
        ],
        "the farthest sides, scaled out to the corner",
    );

    let offset = radial_at(UiRadialGradientShape::Circle, [0.0, 0.0]).line([80.0, 60.0]);
    assert_close(offset.origin, [0.0, 0.0], "at the top-left corner");
    assert_close(
        offset.extent,
        [100.0, 100.0],
        "the whole diagonal, because the farthest corner is the opposite one",
    );
}

/// A stop written in pixels is a fraction of the colour line's length, and a
/// radial gradient measures that along its horizontal ray, as CSS does: an
/// ellipse has a different radius in every direction and a stop has one
/// position.
#[test]
fn a_radial_line_is_as_long_as_its_horizontal_radius() {
    let geometry = radial_at(UiRadialGradientShape::Ellipse, [0.5, 0.5]);
    let length = geometry.line_length([80.0, 60.0]);
    assert!(
        (length - 40.0 * std::f32::consts::SQRT_2).abs() < 1e-3,
        "the horizontal radius, not {length}"
    );
}

/// A conic line is placed at its centre and starts in a direction: up and
/// clockwise, like a linear angle, and one turn long in a box of any size.
#[test]
fn a_conic_line_starts_at_its_angle_around_its_centre() {
    let geometry = |degrees: f32| GradientGeometry::Conic {
        from: UiAngle::radians(degrees.to_radians()),
        center: [0.25, 0.75],
    };
    let up = geometry(0.0).line([80.0, 60.0]);
    assert_close(up.origin, [20.0, 45.0], "the centre, placed in the box");
    assert_close(up.extent, [0.0, -1.0], "starting straight up");
    assert_close(
        geometry(90.0).line([80.0, 60.0]).extent,
        [1.0, 0.0],
        "a quarter turn starts to the right",
    );
    for size in [[80.0, 60.0], [1.0, 400.0]] {
        assert_eq!(
            geometry(30.0).line_length(size),
            1.0,
            "one turn in {size:?}"
        );
    }
}

/// A box with no room has a colour line of no length rather than a line of
/// some accidental one: nothing is divided by it, and no reading of it is a
/// number the shader cannot use.
#[test]
fn a_box_with_no_room_has_a_line_of_no_length() {
    for geometry in [
        at_angle(45.0),
        radial_at(UiRadialGradientShape::Circle, [0.5, 0.5]),
        radial_at(UiRadialGradientShape::Ellipse, [0.5, 0.5]),
    ] {
        for size in [[0.0, 0.0], [-10.0, -10.0]] {
            let line = geometry.line(size);
            assert_close(line.extent, [0.0, 0.0], "no extent");
            assert_eq!(geometry.line_length(size), 0.0, "no length");
        }
    }
}
