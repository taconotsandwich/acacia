// What an outline paints: a ring outside the border box, broken the way its
// style asks, sitting outside everything the box itself takes or clips.

/// Paint a canvas holding one 40x20 box at (10, 10), styled by `css`, over a
/// document that paints nothing of its own.
fn painted_outline(css: &str) -> World {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ margin: 0; padding: 0; width: 100%; height: 100%;",
            " position: relative; }}",
            "#b {{ position: absolute; left: 10px; top: 10px; width: 40px;",
            " height: 20px; color: #ff0000; {} }}",
            "</style>",
            "<div id=\"b\"></div>"
        ),
        css
    );
    let (mut world, _) = input_canvas(&html, 200, 200);
    ui_paint_system(&mut world);
    world
}

/// Every rect the canvas painted, in draw order.
fn painted_rects(world: &World) -> Vec<acacia_ui_paint::UIRectInstance> {
    world.resource::<UIDrawList>().rect_instances.clone()
}

/// The one rect `css` painted, when the box paints nothing else.
fn the_ring(css: &str) -> acacia_ui_paint::UIRectInstance {
    let world = painted_outline(css);
    let mut rects = painted_rects(&world);
    assert_eq!(rects.len(), 1, "one ring was asked for: {rects:?}");
    rects.remove(0)
}

/// The marks a broken outline left along the ring's top edge, by their left
/// edge, in the order they were walked.
fn marks_along_the_top(css: &str) -> Vec<f32> {
    let world = painted_outline(css);
    let rects = painted_rects(&world);
    let top = rects
        .iter()
        .map(|rect| rect.position[1])
        .fold(f32::MAX, f32::min);
    rects
        .iter()
        .filter(|rect| rect.position[1] == top)
        .map(|rect| rect.position[0])
        .collect()
}

/// `outline-style` starts at `none`, so a box nobody outlined draws nothing
/// however wide the outline it was given.
#[test]
fn a_box_nobody_outlined_draws_no_ring() {
    assert!(painted_rects(&painted_outline("")).is_empty());
    assert!(painted_rects(&painted_outline("outline-width: 4px;")).is_empty());
    assert!(painted_rects(&painted_outline("outline: 4px none red;")).is_empty());
}

/// An outline whose width is omitted uses the CSS initial width `medium` (3px)
/// (CSS Basic UI 4 § 3.2).
#[test]
fn an_outline_without_a_width_defaults_to_medium() {
    let ring = the_ring("outline: solid red;");
    assert_eq!(ring.position, [7.0, 7.0]);
    assert_eq!(ring.size, [46.0, 26.0]);
    assert_eq!(ring.border_widths, [3.0; 4]);
    assert_eq!(ring.color, [1.0, 0.0, 0.0, 1.0]);
}

/// The ring hugs the border box: its inner edge is the box's outer edge, and
/// it grows outwards from there.
#[test]
fn a_solid_outline_rings_the_border_box_from_outside() {
    let ring = the_ring("outline: 2px solid #00ff00;");
    assert_eq!(ring.position, [8.0, 8.0]);
    assert_eq!(ring.size, [44.0, 24.0]);
    assert_eq!(
        ring.border_widths, [2.0; 4],
        "an outline is a ring, not a filled block"
    );
    assert_eq!(ring.color, [0.0, 1.0, 0.0, 1.0]);
}

/// `outline-offset` is the gap between the box and the outline's inner edge,
/// and it is signed, so an outline may also be pulled back over its box.
#[test]
fn an_offset_moves_the_ring_without_resizing_the_stroke() {
    let out = the_ring("outline: 2px solid red; outline-offset: 4px;");
    assert_eq!(out.position, [4.0, 4.0]);
    assert_eq!(out.size, [52.0, 32.0]);
    assert_eq!(out.border_widths, [2.0; 4]);

    let over = the_ring("outline: 2px solid red; outline-offset: -2px;");
    assert_eq!(over.position, [10.0, 10.0], "pulled back onto the box");
    assert_eq!(over.size, [40.0, 20.0]);
}

/// `currentcolor` is the initial value, so an outline nobody coloured is drawn
/// in the colour its element's own text is.
#[test]
fn an_uncoloured_outline_takes_the_element_s_own_colour() {
    let ring = the_ring("outline-width: 2px; outline-style: solid;");
    assert_eq!(ring.color, [1.0, 0.0, 0.0, 1.0]);
}

/// The ring keeps a constant distance from the box all the way round, so a
/// rounded box's outline curves on a radius grown by that distance, while a
/// square corner stays square however far out the ring sits.
#[test]
fn the_ring_follows_the_box_s_corners_at_its_own_distance() {
    let rounded = the_ring("border-radius: 6px; outline: 2px solid red; outline-offset: 3px;");
    assert_eq!(rounded.corner_radii, [11.0; 4]);

    let square = the_ring("outline: 2px solid red; outline-offset: 3px;");
    assert_eq!(square.corner_radii, [0.0; 4]);
}

/// A dotted outline takes ink for one step in every two, so its marks are
/// evenly spaced squares of the stroke's own thickness.
#[test]
fn a_dotted_outline_marks_one_step_of_every_two() {
    let world = painted_outline("outline: 2px dotted red;");
    let rects = painted_rects(&world);
    assert!(rects.len() > 8, "a broken ring is many marks: {rects:?}");
    assert!(
        rects.iter().all(|rect| rect.size == [2.0, 2.0]),
        "every mark is a square of the stroke's thickness: {rects:?}"
    );
    assert!(
        rects.iter().all(|rect| rect.border_widths == [0.0; 4]),
        "a mark is filled, not itself a ring: {rects:?}"
    );

    let gaps = steps_between(&marks_along_the_top("outline: 2px dotted red;"));
    let step = gaps.iter().copied().fold(f32::MAX, f32::min);
    assert!(
        gaps.iter().all(|gap| (gap - step).abs() <= 0.01),
        "one mark then one gap, all the way along: {gaps:?}"
    );
}

/// A dashed outline takes ink for three steps in every five, so its marks run
/// in threes with one three-step gap between the runs.
#[test]
fn a_dashed_outline_marks_three_steps_of_every_five() {
    let marks = marks_along_the_top("outline: 2px dashed red;");
    let gaps = steps_between(&marks);
    let step = gaps.iter().copied().fold(f32::MAX, f32::min);
    assert!(
        gaps.iter()
            .all(|gap| (gap - step).abs() <= 0.01 || (gap - 3.0 * step).abs() <= 0.01),
        "within a run the marks touch; between runs they are three steps apart: {gaps:?}"
    );
    assert!(
        gaps.iter().filter(|gap| **gap > step * 1.5).count() >= 2,
        "the top edge should hold whole runs: {gaps:?}"
    );
    assert!(
        !gaps
            .windows(3)
            .any(|run| run.iter().all(|gap| (gap - step).abs() <= 0.01)),
        "a run is three marks and never a fourth: {gaps:?}"
    );

    let dotted = marks_along_the_top("outline: 2px dotted red;");
    assert!(
        marks.len() > dotted.len(),
        "dashed takes more of the edge than dotted: {} against {}",
        marks.len(),
        dotted.len()
    );
}

/// The distance from each mark to the next.
fn steps_between(marks: &[f32]) -> Vec<f32> {
    marks.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

/// A box clips what it and its descendants paint inside it. Its outline is not
/// inside it, so the clip it states never reaches its own ring: the ring is
/// batched against whatever clipped the box, before the box states its own.
#[test]
fn a_box_that_clips_its_content_still_shows_its_own_outline() {
    let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#b { position: absolute; left: 10px; top: 10px; width: 40px; height: 20px;
     overflow: hidden; outline: 2px solid #00ff00; }
#c { width: 200px; height: 200px; background-color: #0000ff; }
</style></head><body><div id="b"><div id="c"></div></div></body></html>"#;
    let (mut world, _) = input_canvas(html, 200, 200);
    ui_paint_system(&mut world);

    let draw_list = world.resource::<UIDrawList>();
    let rects = &draw_list.rect_instances;
    assert_eq!(rects.len(), 2, "the child's fill and the ring: {rects:?}");
    assert_eq!(rects[0].position, [10.0, 10.0], "the child fill paints before the ring");
    assert_eq!(rects[1].position, [8.0, 8.0], "the ring paints on top in step 10");

    let batch_of = |instance: u32| {
        draw_list
            .batches
            .iter()
            .find(|batch| {
                batch.kind == BatchKind::Rect
                    && batch.instance_start <= instance
                    && instance < batch.instance_start + batch.instance_count
            })
            .expect("every instance is drawn by some batch")
    };
    let child_clip = draw_list.scissor(batch_of(0));
    assert_eq!(
        child_clip,
        Some([10, 10, 40, 20]),
        "the box's overflow clip cuts what the box holds"
    );
    let ring_clip = draw_list.scissor(batch_of(1));
    let uncut = match ring_clip {
        None => true,
        Some([x, y, w, h]) => x <= 8 && y <= 8 && x + w >= 52 && y + h >= 32,
    };
    assert!(
        uncut,
        "while the box's own clip must not cut the ring outside it: {ring_clip:?}"
    );
}

/// The marks of a dotted outline walk the whole ring at one even step and ink
/// every other one. Round the 40x20 box the ring's middle is 42 by 22 at
/// (9, 9): 128 pixels, 64 steps of 2px, so 32 marks, the first half a step in
/// and the rest four pixels apart, on all four sides.
#[test]
fn a_dotted_outline_s_marks_walk_the_whole_ring() {
    let world = painted_outline("outline: 2px dotted red;");
    let rects = painted_rects(&world);
    assert_eq!(rects.len(), 32, "every other step of 64: {rects:?}");

    let top = marks_along_the_top("outline: 2px dotted red;");
    assert_eq!(top.len(), 11, "{top:?}");
    for (index, x) in top.iter().enumerate() {
        let expected = 9.0 + 4.0 * index as f32;
        assert!(
            (x - expected).abs() < 1e-3,
            "mark {index} at {x}, not {expected}: {top:?}"
        );
    }
    for rect in &rects {
        let [x, y] = rect.position;
        assert!(
            x >= 8.0 - 1e-3 && y >= 8.0 - 1e-3 && x + 2.0 <= 52.0 + 1e-3 && y + 2.0 <= 32.0 + 1e-3,
            "a mark off the ring: {rect:?}"
        );
    }
    let on = |side: fn(&acacia_ui_paint::UIRectInstance) -> bool| rects.iter().any(side);
    assert!(on(|rect| rect.position[0] == 50.0), "marks down the right side");
    assert!(on(|rect| rect.position[1] == 30.0), "marks along the bottom");
    assert!(on(|rect| rect.position[0] == 8.0), "marks up the left side");
}

/// Round a rounded box the marks bend with the corners: every mark stands on
/// the middle of the ring, and each is no further from the one before it
/// than the two steps walked between them.
#[test]
fn a_dotted_outline_bends_its_marks_round_rounded_corners() {
    let world = painted_outline("border-radius: 6px; outline: 2px dotted red;");
    let centres: Vec<[f32; 2]> = painted_rects(&world)
        .iter()
        .map(|rect| [rect.position[0] + 1.0, rect.position[1] + 1.0])
        .collect();
    // The ring's middle is the 42 by 22 box at (9, 9) with 7px corners: the
    // 8px outer radius less half the stroke.
    let (centre, half, radius) = ([30.0f32, 20.0f32], [21.0f32, 11.0f32], 7.0f32);
    let distance_from_middle = |[x, y]: [f32; 2]| {
        let q = [
            (x - centre[0]).abs() - (half[0] - radius),
            (y - centre[1]).abs() - (half[1] - radius),
        ];
        q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - radius
    };
    for mark in &centres {
        assert!(
            distance_from_middle(*mark).abs() < 1e-3,
            "a mark off the ring's middle: {mark:?}"
        );
    }
    let length = 2.0 * (42.0 - 14.0) + 2.0 * (22.0 - 14.0) + 2.0 * std::f32::consts::PI * radius;
    let step = length / (length / 2.0).round();
    for pair in centres.windows(2) {
        let gap = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
        assert!(
            gap <= 2.0 * step + 1e-3,
            "marks {pair:?} are {gap} apart, more than two steps of {step}"
        );
    }
}

/// An outline is drawn at the opacity the compositor carries for its box,
/// down to none at all.
#[test]
fn an_outline_fades_with_the_opacity_the_compositor_carries() {
    let html = concat!(
        "<style>",
        "html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }",
        "#b { position: absolute; left: 10px; top: 10px; width: 40px; height: 20px;",
        " outline: 2px solid #00ff00; }",
        "</style>",
        "<div id=\"b\"></div>"
    );
    for carried in [0.5, 0.0] {
        let (world, _) = layered_canvas(html, &[("#b", carried)]);
        let rects = painted_rects(&world);
        assert_eq!(rects.len(), 1, "one ring: {rects:?}");
        assert_eq!(rects[0].color, [0.0, 1.0, 0.0, carried], "carrying {carried}");
    }
}
