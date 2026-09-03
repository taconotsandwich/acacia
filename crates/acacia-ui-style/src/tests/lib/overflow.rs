// -----------------------------------------------------------------------
// The two overflow axes are read as a pair, so one answer feeds clipping,
// scroll extents, wheel routing and hit testing.
// -----------------------------------------------------------------------

fn axes(x: Overflow, y: Overflow) -> OverflowAxes {
    ComputedStyle {
        overflow_x: x,
        overflow_y: y,
        ..Default::default()
    }
    .overflow()
}

#[test]
fn an_axis_left_visible_beside_a_contained_one_scrolls_instead_of_spilling() {
    assert_eq!(
        axes(Overflow::Visible, Overflow::Hidden),
        OverflowAxes {
            x: Overflow::Auto,
            y: Overflow::Hidden
        },
        "a box never scrolls one axis while spilling out of the other"
    );
    assert_eq!(
        axes(Overflow::Scroll, Overflow::Visible),
        OverflowAxes {
            x: Overflow::Scroll,
            y: Overflow::Auto
        }
    );
}

#[test]
fn an_axis_left_clipped_beside_a_contained_one_hides() {
    assert_eq!(
        axes(Overflow::Clip, Overflow::Scroll),
        OverflowAxes {
            x: Overflow::Hidden,
            y: Overflow::Scroll
        },
        "`clip` beside a scrolling axis cuts without becoming a scroll container"
    );
}

#[test]
fn two_uncontained_axes_are_left_as_authored() {
    assert_eq!(
        axes(Overflow::Clip, Overflow::Visible),
        OverflowAxes {
            x: Overflow::Clip,
            y: Overflow::Visible
        },
        "`clip` beside `visible` is the one pair that cuts a single axis"
    );
    assert_eq!(
        axes(Overflow::Visible, Overflow::Visible),
        OverflowAxes {
            x: Overflow::Visible,
            y: Overflow::Visible
        }
    );
}

#[test]
fn a_clipped_axis_keeps_the_border_box_and_a_spilling_one_bounds_nothing() {
    let box_ = [10.0, 20.0, 100.0, 50.0];
    assert_eq!(
        axes(Overflow::Visible, Overflow::Visible).clip_box(box_),
        None,
        "a box that cuts nothing confines its descendants to nothing"
    );

    let [x, y, width, height] = axes(Overflow::Clip, Overflow::Visible)
        .clip_box(box_)
        .expect("a cut axis confines descendants");
    assert_eq!([x, width], [10.0, 100.0], "the cut axis keeps its edges");
    assert!(
        y < 0.0 && y + height > 100_000.0,
        "the spilling axis reaches past any canvas"
    );

    assert_eq!(
        axes(Overflow::Hidden, Overflow::Scroll).clip_box(box_),
        Some(box_),
        "two cut axes confine descendants to the border box"
    );
}

#[test]
fn scrolling_axes_are_the_ones_a_wheel_may_move() {
    assert!(Overflow::Scroll.scrolls() && Overflow::Auto.scrolls());
    assert!(!Overflow::Hidden.scrolls() && !Overflow::Clip.scrolls());
    assert!(!Overflow::Visible.scrolls() && !Overflow::Visible.clips());
    assert!(Overflow::Clip.clips() && Overflow::Hidden.clips());
}
