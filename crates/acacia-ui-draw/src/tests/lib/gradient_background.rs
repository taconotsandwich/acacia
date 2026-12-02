// -----------------------------------------------------------------------
// Authored gradients: the background layer an element draws for itself,
// which is the box `background-clip` named, filled from a rasterized ramp.
// -----------------------------------------------------------------------

/// Every gradient the frame drew, in the order its batches drew them.
fn painted_gradients(world: &World) -> Vec<acacia_ui_paint::UiGradientDrawInstance> {
    let list = world.resource::<UiDrawList>();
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
        r#"<html><head><style>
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
    let list = world.resource::<UiDrawList>();
    assert!(
        list.layers
            .chains()
            .any(|(_, chain)| chain.contains(&acacia_ui_paint::UiEffect::ColorMatrix(
                acacia_ui_paint::UiColorMatrix::opacity(0.5)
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
        world.resource::<UiDrawList>().gradient_stops.len(),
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
