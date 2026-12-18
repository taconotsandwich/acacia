// -----------------------------------------------------------------------
// Where a popup lands.
//
// Placement is a function of four rectangles, so these ask it directly. Each
// number below is one a reader can check against the constants: the anchor
// spans 80..120 across and 90..110 down, and the popup is 60 by 30.
// -----------------------------------------------------------------------

/// The canvas these placements are measured inside.
const VIEWPORT: [f32; 4] = [0.0, 0.0, 200.0, 200.0];

/// A 40x20 anchor in the middle of it, with room on all four sides.
const ANCHOR: [f32; 4] = [80.0, 90.0, 40.0, 20.0];

/// The popup being placed against it.
const SIZE: [f32; 2] = [60.0, 30.0];

#[test]
fn a_popup_opens_on_the_side_it_asked_for() {
    let of = |side| {
        place_popup(
            ANCHOR,
            SIZE,
            VIEWPORT,
            placement(side, UIPopupAlignment::Start),
        )
    };

    assert_eq!(
        of(UIPopupSide::Top).origin,
        [80.0, 60.0],
        "above the anchor is its top edge less the popup's own height"
    );
    assert_eq!(
        of(UIPopupSide::Bottom).origin,
        [80.0, 110.0],
        "below the anchor is its bottom edge"
    );
    assert_eq!(
        of(UIPopupSide::Left).origin,
        [20.0, 90.0],
        "left of the anchor is its left edge less the popup's own width"
    );
    assert_eq!(
        of(UIPopupSide::Right).origin,
        [120.0, 90.0],
        "right of the anchor is its right edge"
    );

    for side in [
        UIPopupSide::Top,
        UIPopupSide::Right,
        UIPopupSide::Bottom,
        UIPopupSide::Left,
    ] {
        assert_eq!(
            of(side).side,
            side,
            "a side with room on it is not flipped away from"
        );
    }
}

#[test]
fn alignment_runs_along_the_axis_the_side_does_not() {
    let of =
        |side, alignment| place_popup(ANCHOR, SIZE, VIEWPORT, placement(side, alignment)).origin;

    // Opening below lines the popup up across the anchor, which spans 80..120
    // against a popup 60 wide.
    assert_eq!(
        of(UIPopupSide::Bottom, UIPopupAlignment::Start),
        [80.0, 110.0]
    );
    assert_eq!(
        of(UIPopupSide::Bottom, UIPopupAlignment::Center),
        [70.0, 110.0]
    );
    assert_eq!(
        of(UIPopupSide::Bottom, UIPopupAlignment::End),
        [60.0, 110.0]
    );

    // Opening to the right lines it up down the anchor, which spans 90..110
    // against a popup 30 tall.
    assert_eq!(
        of(UIPopupSide::Right, UIPopupAlignment::Start),
        [120.0, 90.0]
    );
    assert_eq!(
        of(UIPopupSide::Right, UIPopupAlignment::Center),
        [120.0, 85.0]
    );
    assert_eq!(of(UIPopupSide::Right, UIPopupAlignment::End), [120.0, 80.0]);
}

#[test]
fn an_offset_is_a_gap_along_the_side_the_popup_opens_on() {
    let of = |side, offset| place_popup(ANCHOR, SIZE, VIEWPORT, spaced(side, offset)).origin;

    assert_eq!(
        of(UIPopupSide::Bottom, px(8.0)),
        [80.0, 118.0],
        "eight pixels below the anchor's bottom edge"
    );
    assert_eq!(
        of(UIPopupSide::Top, px(8.0)),
        [80.0, 52.0],
        "and eight above its top edge: a gap opens the way the popup does"
    );

    // A percentage is a percentage of the anchor's extent along that side, so
    // the same offset means the same thing against anchors of any size: half
    // of the anchor's 20 of height below it...
    assert_eq!(of(UIPopupSide::Bottom, percent(50.0)), [80.0, 120.0]);
    // ...and half of its 40 of width beside it.
    assert_eq!(of(UIPopupSide::Right, percent(50.0)), [140.0, 90.0]);

    assert_eq!(
        of(
            UIPopupSide::Bottom,
            UILengthPercentage {
                value: 4.0,
                unit: UILengthPercentageUnit::Em,
            }
        ),
        [80.0, 110.0],
        "a unit that needs a font or a viewport is measured against neither \
         here, so it is no gap at all"
    );
}

#[test]
fn a_popup_with_no_room_on_the_side_it_asked_for_flips_to_the_other_one() {
    // Ten pixels of room above the anchor is not the thirty this popup needs.
    let near_the_top = [80.0, 10.0, 40.0, 20.0];
    let placed = place_popup(
        near_the_top,
        SIZE,
        VIEWPORT,
        placement(UIPopupSide::Top, UIPopupAlignment::Start),
    );

    assert_eq!(
        placed.side,
        UIPopupSide::Bottom,
        "the opposite side has room, so the popup opens on it"
    );
    assert_eq!(
        placed.origin,
        [80.0, 30.0],
        "and is placed against the anchor from there, not shifted down from above"
    );
}

#[test]
fn a_popup_with_room_on_neither_side_keeps_the_one_it_asked_for() {
    // A 60-tall canvas leaves 20 above the anchor and 20 below it, against a
    // popup that needs 30 either way.
    let squeezed = [80.0, 20.0, 40.0, 20.0];
    let placed = place_popup(
        squeezed,
        SIZE,
        [0.0, 0.0, 200.0, 60.0],
        placement(UIPopupSide::Top, UIPopupAlignment::Start),
    );

    assert_eq!(
        placed.side,
        UIPopupSide::Top,
        "flipping chooses between two sides and neither is better, so what the \
         author asked for stands"
    );
    assert_eq!(
        placed.origin,
        [80.0, 0.0],
        "and the box is shifted until what is left of it is in view"
    );
}

#[test]
fn a_popup_is_shifted_along_both_axes_until_it_is_inside_the_viewport() {
    // Hard against the right edge as well as short of room above and below.
    let cornered = [170.0, 20.0, 40.0, 20.0];
    let placed = place_popup(
        cornered,
        SIZE,
        [0.0, 0.0, 200.0, 60.0],
        placement(UIPopupSide::Top, UIPopupAlignment::Start),
    );

    assert_eq!(
        placed.origin,
        [140.0, 0.0],
        "the shift is along both axes: the side's own axis brings it down from \
         above the canvas, and the alignment's brings it in from the right edge"
    );
}

#[test]
fn a_popup_too_large_for_the_viewport_shows_its_start() {
    let placed = place_popup(
        [10.0, 10.0, 10.0, 10.0],
        [80.0, 80.0],
        [0.0, 0.0, 50.0, 50.0],
        placement(UIPopupSide::Bottom, UIPopupAlignment::Start),
    );

    assert_eq!(
        placed.origin,
        [0.0, 0.0],
        "a box longer than the space it is fitted into cannot be inside it, so \
         it is pinned to the near edge: its start is what a reader can use"
    );
}

#[test]
fn a_point_anchor_is_a_box_of_no_size() {
    let point = [100.0, 100.0, 0.0, 0.0];
    let of = |placement| place_popup(point, [40.0, 20.0], [0.0, 0.0, 400.0, 400.0], placement).origin;

    assert_eq!(
        of(spaced(UIPopupSide::Bottom, px(4.0))),
        [100.0, 104.0],
        "the point is both edges of the anchor, so a gap opens from it"
    );
    assert_eq!(
        of(placement(UIPopupSide::Bottom, UIPopupAlignment::Center)),
        [80.0, 100.0],
        "and centring against it centres the popup on it"
    );
    assert_eq!(
        of(spaced(UIPopupSide::Bottom, percent(50.0))),
        [100.0, 100.0],
        "half of an extent of nothing is nothing"
    );
}

#[test]
fn a_popup_placed_on_its_side_is_shifted_into_view_and_never_flipped() {
    // The same ten pixels above the anchor that flip a popup that may flip.
    let near_the_top = [80.0, 10.0, 40.0, 20.0];
    let placed = crate::popup::place_popup_on_side(
        near_the_top,
        SIZE,
        VIEWPORT,
        placement(UIPopupSide::Top, UIPopupAlignment::Start),
    );

    assert_eq!(placed.side, UIPopupSide::Top, "it stays on the side it was drawn for");
    assert_eq!(placed.origin, [80.0, 0.0], "and is shifted down into view");
}

#[test]
fn the_slide_is_how_far_the_shift_moved_the_popup() {
    let cornered = [170.0, 20.0, 40.0, 20.0];
    let placed = place_popup(
        cornered,
        SIZE,
        [0.0, 0.0, 200.0, 60.0],
        placement(UIPopupSide::Top, UIPopupAlignment::Start),
    );
    assert_eq!(placed.slide, [-30.0, 10.0], "from [170, -10] to [140, 0]");

    let roomy = place_popup(
        ANCHOR,
        SIZE,
        VIEWPORT,
        placement(UIPopupSide::Bottom, UIPopupAlignment::Start),
    );
    assert_eq!(roomy.slide, [0.0, 0.0], "a popup with room is not moved");
}

#[test]
fn a_popup_centred_against_an_odd_anchor_keeps_its_half_pixel() {
    // A 25-wide anchor centres a 60-wide popup at 62.5 across.
    let odd = [80.0, 90.0, 25.0, 20.0];
    let placed = place_popup(
        odd,
        SIZE,
        VIEWPORT,
        placement(UIPopupSide::Bottom, UIPopupAlignment::Center),
    );

    assert_eq!(placed.origin, [62.5, 110.0]);
    assert_eq!(placed.slide, [0.0, 0.0], "and has not moved it");
}

#[test]
fn a_popup_is_kept_inside_a_viewport_that_starts_before_the_canvas() {
    // A canvas mounted at an element starts inside the window it is drawn
    // on, so the box its popups are kept inside starts before its origin.
    let viewport = [-100.0, -100.0, 300.0, 300.0];

    let below = place_popup(
        [10.0, 150.0, 40.0, 20.0],
        SIZE,
        viewport,
        placement(UIPopupSide::Bottom, UIPopupAlignment::Start),
    );
    assert_eq!(below.origin, [10.0, 170.0], "the viewport ends at 200");

    let flipped = place_popup(
        [-90.0, 0.0, 10.0, 10.0],
        SIZE,
        viewport,
        placement(UIPopupSide::Left, UIPopupAlignment::Start),
    );
    assert_eq!(
        flipped.origin,
        [-80.0, 0.0],
        "the left has no room past -100, so it flips right, and stays left \
         of the canvas's own origin"
    );
}

#[test]
fn an_arrow_at_its_parents_vertical_midpoint_reads_the_bottom_corner_radii() {
    let html = concat!(
        r#"<!DOCTYPE html><html><head><style>"#,
        r#"html, body { margin: 0; padding: 0; width: 200px; height: 200px; position: relative; }"#,
        r#"#anchor { position: absolute; left: 0; top: 100px; width: 20px; height: 20px; }"#,
        r#"#pop { width: 100px; height: 40px; }"#,
        r#"#panel { position: relative; width: 100px; height: 40px; border-top-left-radius: 20px; }"#,
        r#"#arrow { position: absolute; left: 0; top: 15px; width: 10px; height: 10px; }"#,
        r#"</style></head><body><div id="anchor"></div>"#,
        r#"<div id="pop" popover="auto"><div id="panel"><div id="arrow" acacia-popover-arrow></div></div></div>"#,
        r#"</body></html>"#,
    );
    let (mut world, entity) = crate::test_support::systems::input_canvas(html, 200, 200);
    let anchor = crate::test_support::systems::node_index(&world, entity, "#anchor");
    let pop = crate::test_support::systems::node_index(&world, entity, "#pop");
    let arrow = crate::test_support::systems::node_index(&world, entity, "#arrow");
    {
        let store = world.resource_mut::<crate::UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        assert!(state.open_popup(
            pop,
            UIPopupAnchor::Element(anchor),
            placement(UIPopupSide::Bottom, UIPopupAlignment::Start),
            plain(),
        ));
    }
    crate::test_support::systems::settle_documents(&mut world);
    crate::systems::ui_popup_placement_system(&mut world);

    let store = world.resource::<crate::UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.popups.nudge(arrow), Some([5.0, 0.0]));
}
