// -----------------------------------------------------------------------
// Authored gradients: the background layer an element draws for itself,
// which is the box `background-clip` named, filled from a rasterized ramp.
// -----------------------------------------------------------------------

/// Every gradient the frame drew, in the order its batches drew them.
fn painted_gradients(world: &World) -> Vec<acacia_ui_paint::UIGradientDrawInstance> {
    let list = world.resource::<UIDrawList>();
    let mut painted = Vec::new();
    for batch in &list.batches {
        if batch.kind != BatchKind::Gradient {
            continue;
        }
        let start = batch.instance_start as usize;
        let end = start + batch.instance_count as usize;
        painted.extend_from_slice(&list.gradient_instances[start..end]);
    }
    painted
}

/// A document of side-by-side panels, each carrying its own inline style, so
/// one paint pass can be asked what two elements did differently.
fn panels_doc(panels: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }}
div {{ display: flex; box-sizing: border-box; height: 40px; flex-shrink: 0; }}
</style></head><body>{panels}</body></html>"#
    )
}

const TO_RIGHT: &str = "linear-gradient(to right, rgb(255, 0, 0), rgb(0, 0, 255))";

/// A gradient paints at the box `background-clip` named, with that box's own
/// contour: the clip is geometry here exactly as it is for a colour fill, so a
/// gradient is bounded by the rounded corners rather than by a scissor.
#[test]
fn a_gradient_paints_inside_the_box_background_clip_named() {
    let doc = clipped_doc("border-box", &format!("background-image: {TO_RIGHT};"));
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 1, "one gradient: {painted:?}");
    assert_eq!(painted[0].position, [0.0, 0.0]);
    assert_eq!(painted[0].size, [100.0, 60.0]);
    assert_eq!(painted[0].corner_radii, [12.0; 4], "the element's contour");

    let doc = clipped_doc(
        "content-box",
        &format!("background-origin: content-box; background-image: {TO_RIGHT};"),
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 1, "one gradient: {painted:?}");
    assert_eq!(painted[0].position, [15.0, 15.0]);
    assert_eq!(painted[0].size, [70.0, 30.0]);
    assert_eq!(
        painted[0].corner_radii, [0.0; 4],
        "a 15px inset squares off"
    );
}

/// A gradient replaces a url rather than joining it: `background-image` is one
/// layer, and the cascade hands it to whichever rule wrote it last.
#[test]
fn a_gradient_and_a_url_are_the_same_layer() {
    let doc = clipped_doc(
        "border-box",
        &format!(r#"background-image: url("frames/mat.png"); background-image: {TO_RIGHT};"#),
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    assert_eq!(painted_gradients(&world).len(), 1);
    assert!(
        painted_image_quads(&world).is_empty(),
        "the url the gradient replaced paints nothing"
    );
}

/// Opacity reaches a gradient the way it reaches every other primitive: as a
/// multiplier on the colour the instance carries, which the shader applies to
/// each texel the ramp yields.
#[test]
fn opacity_multiplies_into_the_colour_a_gradient_samples_with() {
    let single = panels_doc(&format!(
        r#"<div style="width: 80px; opacity: 0.5; background-image: {TO_RIGHT};"></div>"#
    ));
    let (mut world, _entity) = input_canvas(&single, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 1, "one gradient: {painted:?}");
    assert_eq!(painted[0].color, [1.0, 1.0, 1.0, 0.5]);

    // When a box combines multiple overlapping primitives (background fill + border + gradient),
    // CSS group opacity isolates the box into an offscreen layer instead of double-blending.
    let multi = clipped_doc("border-box", &format!("opacity: 0.5; background-image: {TO_RIGHT};"));
    let (mut world, _entity) = input_canvas(&multi, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 1, "one gradient in group layer: {painted:?}");
    assert_eq!(painted[0].color, [1.0, 1.0, 1.0, 1.0]);
    let list = world.resource::<UIDrawList>();
    assert!(
        list.layers
            .chains()
            .any(|(_, chain)| chain.contains(&acacia_ui_paint::UIEffect::ColorMatrix(
                acacia_ui_paint::UIColorMatrix::opacity(0.5)
            ))),
        "multi-primitive translucent box isolates group opacity layer"
    );
}

/// Two elements whose stops agree share one stop slice in `gradient_stops`
/// however differently their colour lines run.
#[test]
fn two_elements_with_the_same_colours_share_one_stop_range() {
    let doc = panels_doc(&format!(
        r#"<div style="width: 70px; background-image: {TO_RIGHT};"></div>
<div style="width: 120px; background-image: linear-gradient(to bottom, rgb(255, 0, 0), rgb(0, 0, 255));"></div>"#
    ));
    let (mut world, _entity) = input_canvas(&doc, 400, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 2, "two gradients: {painted:?}");
    assert_eq!(
        (painted[0].stop_start, painted[0].stop_count),
        (painted[1].stop_start, painted[1].stop_count),
        "the same colours share one slice of the stop buffer"
    );
    assert_eq!(
        world.resource::<UIDrawList>().gradient_stops.len(),
        2,
        "so only one stop range was emitted"
    );
    assert_ne!(
        painted[0].geometry, painted[1].geometry,
        "while each keeps its own colour line"
    );
}

/// A stop written in pixels is a fraction of a colour line the box decides the
/// length of, so the same declaration in two differently sized boxes gives two
/// different stop slices -- and in two boxes of one size shares one.
#[test]
fn a_pixel_stop_is_resolved_against_the_box_it_paints() {
    let banded = "linear-gradient(to right, rgb(255, 0, 0) 35px, rgb(0, 0, 255) 35px)";
    let doc = panels_doc(&format!(
        r#"<div style="width: 70px; background-image: {banded};"></div>
<div style="width: 140px; background-image: {banded};"></div>
<div style="width: 70px; background-image: {banded};"></div>"#
    ));
    let (mut world, _entity) = input_canvas(&doc, 400, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 3, "three gradients: {painted:?}");
    assert_eq!(
        (painted[0].stop_start, painted[0].stop_count),
        (painted[2].stop_start, painted[2].stop_count),
        "two boxes of one width resolve the same stop the same way"
    );
    assert_ne!(
        (painted[0].stop_start, painted[0].stop_count),
        (painted[1].stop_start, painted[1].stop_count),
        "a wider box puts the band somewhere else"
    );
}

/// The stop offsets `gradient` samples, as fractions of its colour line.
fn gradient_stop_offsets(world: &World, gradient: &acacia_ui_paint::UIGradientDrawInstance) -> Vec<f32> {
    let list = world.resource::<UIDrawList>();
    let start = gradient.stop_start as usize;
    list.gradient_stops[start..start + gradient.stop_count as usize]
        .iter()
        .map(|stop| stop.offset)
        .collect()
}

/// The centre a radial or conic gradient was painted around.
fn gradient_center(gradient: &acacia_ui_paint::UIGradientDrawInstance) -> [f32; 2] {
    match gradient.geometry {
        acacia_ui_paint::GradientGeometry::Radial { center, .. }
        | acacia_ui_paint::GradientGeometry::Conic { center, .. } => center,
        acacia_ui_paint::GradientGeometry::Linear { .. } => panic!("a linear gradient has no centre"),
    }
}

fn assert_centre(actual: [f32; 2], expected: [f32; 2]) {
    assert!(
        (actual[0] - expected[0]).abs() < 1e-4 && (actual[1] - expected[1]).abs() < 1e-4,
        "expected {expected:?}, got {actual:?}"
    );
}

/// A gradient placed in the padding box is extended out to the border box it
/// is clipped to wherever the box sits on the canvas: the quad covers the
/// clip, and its stops move so each colour stays where the padding box put it.
#[test]
fn a_gradient_is_extended_to_its_clip_wherever_the_box_sits() {
    let doc = clipped_doc(
        "border-box",
        "margin: 30px 0 0 20px; background-image: linear-gradient(to bottom, rgb(255, 0, 0), rgb(0, 0, 255));",
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 1, "one gradient: {painted:?}");
    assert_eq!(painted[0].position, [20.0, 30.0], "the quad is the border box");
    assert_eq!(painted[0].size, [100.0, 60.0]);
    // The padding box runs from 10px to 50px down the 60px border box.
    let offsets = gradient_stop_offsets(&world, &painted[0]);
    for expected in [1.0 / 6.0, 5.0 / 6.0] {
        assert!(
            offsets.iter().any(|offset| (offset - expected).abs() < 1e-4),
            "a stop at {expected}: {offsets:?}"
        );
    }
}

/// A circle centred a quarter of the way into the padding box is still
/// centred there once its quad is extended to the border box.
#[test]
fn a_radial_gradient_keeps_its_centre_when_extended_to_its_clip() {
    let doc = clipped_doc(
        "border-box",
        "background-image: radial-gradient(circle at 25% 25%, rgb(255, 0, 0), rgb(0, 0, 255));",
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 1, "one gradient: {painted:?}");
    assert_eq!(painted[0].size, [100.0, 60.0], "the quad is the border box");
    // A quarter into the 80 by 40 padding box at (10, 10) is (30, 20).
    assert_centre(gradient_center(&painted[0]), [0.3, 20.0 / 60.0]);
}

/// A centre written from the right and bottom edges sits that far in from
/// them.
#[test]
fn a_centre_written_from_the_far_edges_is_measured_back_from_them() {
    let conic = "conic-gradient(at right 10px bottom 10px, rgb(255, 0, 0), rgb(0, 0, 255))";
    let doc = panels_doc(&format!(
        r#"<div style="width: 100px; background-image: {conic};"></div>"#
    ));
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 1, "one gradient: {painted:?}");
    assert_centre(gradient_center(&painted[0]), [0.9, 0.75]);
}

/// Explicitly sized and positioned gradient layers place and tile within their
/// positioning box instead of stretching to the whole box.
#[test]
fn sized_and_positioned_gradient_layers_respect_size_position_and_repeat() {
    let doc = panels_doc(
        r#"<div style="
            width: 100px;
            height: 60px;
            background-image: linear-gradient(to bottom, rgb(255, 0, 0), rgb(0, 0, 255)),
                              linear-gradient(to right, rgb(0, 255, 0), rgb(255, 255, 0));
            background-size: 20px 20px, 50% 100%;
            background-position: right 10px bottom 5px, left top;
            background-repeat: no-repeat, repeat-x;
        "></div>"#,
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    // Bottom layer: 50px x 60px repeated twice horizontally -> 2 quads ([0,0,50,60] and [50,0,50,60]).
    // Top layer: 20px x 20px positioned at right 10px bottom 5px = (70, 35) no-repeat -> 1 quad.
    assert_eq!(painted.len(), 3, "three gradient quads: {painted:?}");
    assert_eq!(painted[0].position, [0.0, 0.0]);
    assert_eq!(painted[0].size, [50.0, 60.0]);
    assert_eq!(painted[1].position, [50.0, 0.0]);
    assert_eq!(painted[1].size, [50.0, 60.0]);
    assert_eq!(painted[2].position, [70.0, 35.0]);
    assert_eq!(painted[2].size, [20.0, 20.0]);
}

#[test]
fn a_one_pixel_gradient_tile_repeats_across_its_axis() {
    let doc = panels_doc(
        r#"<div style="
            width: 4px;
            height: 10px;
            background-image: linear-gradient(to bottom, rgb(255, 0, 0), rgb(0, 0, 255));
            background-size: 1px 10px;
            background-repeat: repeat-x;
        "></div>"#,
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    let positions: Vec<[f32; 2]> = painted.iter().map(|quad| quad.position).collect();
    assert_eq!(
        positions,
        vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]],
        "a 1px repeat-x step tiles across the full 4px width"
    );
}

#[test]
fn an_elliptical_radial_gradient_within_equal_box_tolerance_uses_clip_box() {
    let doc = panels_doc(
        r#"<div style="
            width: 100px;
            height: 60px;
            padding-bottom: 0.0005px;
            background-origin: content-box;
            background-clip: border-box;
            background-image: radial-gradient(rgb(255, 0, 0), rgb(0, 0, 255));
        "></div>"#,
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 1);
    assert_eq!(
        painted[0].size,
        [100.0, 60.0],
        "boxes differing within tolerance paint the exact clip box"
    );
}

#[test]
fn a_diagonal_linear_gradient_extends_to_its_clip_at_any_offset() {
    let doc = clipped_doc(
        "border-box",
        "margin: 30px 0 0 20px; background-image: linear-gradient(135deg, rgb(255, 0, 0), rgb(0, 0, 255));",
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_gradients(&world);
    assert_eq!(painted.len(), 1);
    let offsets = gradient_stop_offsets(&world, &painted[0]);
    for expected in [0.125, 0.875] {
        assert!(
            offsets.iter().any(|offset| (offset - expected).abs() < 1e-4),
            "diagonal projection expects a stop at {expected}, got {offsets:?}"
        );
    }
}
