// -----------------------------------------------------------------------
// Background clipping and sampler policies: which of an element's three
// boxes its background paints inside, and how every image it paints is
// filtered.
// -----------------------------------------------------------------------

/// The fill an element's background colour paints, as
/// `[x, y, width, height]` plus its corner radii.
///
/// A fill is a rect with no border widths, which is what separates the
/// background from the ring the border paints as a second instance.
fn background_fill(world: &World, color: [f32; 4]) -> ([f32; 4], [f32; 4]) {
    let list = world.resource::<UIDrawList>();
    let fill = list
        .rect_instances
        .iter()
        .find(|rect| rect.border_widths == [0.0; 4] && rect.color == color)
        .unwrap_or_else(|| panic!("the background colour is painted: {:?}", list.rect_instances));
    (
        [
            fill.position[0],
            fill.position[1],
            fill.size[0],
            fill.size[1],
        ],
        fill.corner_radii,
    )
}

/// The quad every image batch drew, with the sampler its batch is bound to.
fn painted_image_quads(world: &World) -> Vec<([f32; 4], acacia_ui_api::UIImageSampler)> {
    let list = world.resource::<UIDrawList>();
    let mut painted = Vec::new();
    for batch in &list.batches {
        if batch.kind != BatchKind::Image {
            continue;
        }
        let start = batch.instance_start as usize;
        let end = start + batch.instance_count as usize;
        for quad in &list.image_instances[start..end] {
            painted.push((
                [
                    quad.instance.position[0],
                    quad.instance.position[1],
                    quad.instance.size[0],
                    quad.instance.size[1],
                ],
                batch.image_sampler,
            ));
        }
    }
    painted
}

/// A 100x60 border box with a 10px border, 5px padding and a 12px radius, so
/// each of the three clip boxes is a different rectangle with a different
/// contour: `[0, 0, 100, 60]`, `[10, 10, 80, 40]` and `[15, 15, 70, 30]`.
fn clipped_doc(clip: &str, extra: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }}
#panel {{
  display: flex;
  box-sizing: border-box;
  width: 100px;
  height: 60px;
  border-width: 10px;
  border-style: solid;
  border-color: rgba(0, 0, 255, 1);
  padding: 5px;
  border-radius: 12px;
  background-color: rgba(255, 0, 0, 1);
  background-clip: {clip};
  {extra}
}}
</style></head><body><div id="panel"></div></body></html>"#
    )
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

/// The initial value paints the whole border box, which is what every
/// background did before clipping existed.
#[test]
fn a_border_box_background_covers_the_element() {
    let (mut world, _entity) = input_canvas(&clipped_doc("border-box", ""), 200, 200);
    ui_paint_system(&mut world);

    let (rect, radii) = background_fill(&world, RED);
    assert_eq!(rect, [0.0, 0.0, 100.0, 60.0]);
    assert_eq!(radii, [12.0; 4], "an unclipped background keeps its contour");
}

/// `padding-box` stops the background at the inside of the border, and reduces
/// the radii by the border it no longer reaches so the fill sits flush against
/// the ring painted over it rather than poking out of it.
#[test]
fn a_padding_box_background_stops_at_the_inside_of_the_border() {
    let (mut world, _entity) = input_canvas(&clipped_doc("padding-box", ""), 200, 200);
    ui_paint_system(&mut world);

    let (rect, radii) = background_fill(&world, RED);
    assert_eq!(rect, [10.0, 10.0, 80.0, 40.0]);
    assert_eq!(radii, [2.0; 4], "12px radius less a 10px border");
}

/// `content-box` stops it at the inside of the padding as well, and a corner
/// whose inset outruns its radius simply squares off rather than going
/// negative.
#[test]
fn a_content_box_background_stops_at_the_inside_of_the_padding() {
    let (mut world, _entity) = input_canvas(&clipped_doc("content-box", ""), 200, 200);
    ui_paint_system(&mut world);

    let (rect, radii) = background_fill(&world, RED);
    assert_eq!(rect, [15.0, 15.0, 70.0, 30.0]);
    assert_eq!(radii, [0.0; 4], "a 15px inset outruns a 12px radius");
}

/// The image is clipped with the colour, and is fitted to the clip: a
/// background sized against the border box it no longer reaches would cover
/// the wrong rectangle.
#[test]
fn a_clipped_background_image_is_painted_inside_the_same_box() {
    let doc = clipped_doc(
        "content-box",
        r#"background-origin: content-box; background-image: url("frames/mat.png");"#,
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_image_quads(&world);
    assert_eq!(painted.len(), 1, "one backdrop: {painted:?}");
    assert_eq!(painted[0].0, [15.0, 15.0, 70.0, 30.0]);
}

#[test]
fn background_origin_positions_independently_of_background_clip() {
    let doc = clipped_doc(
        "content-box",
        r#"background-origin: padding-box; background-image: url("frames/mat.png");"#,
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_image_quads(&world);
    assert_eq!(painted.len(), 1);
    assert_eq!(painted[0].0, [10.0, 10.0, 80.0, 40.0]);

    let list = world.resource::<UIDrawList>();
    let img_batch = list
        .batches
        .iter()
        .find(|batch| batch.kind == BatchKind::Image)
        .unwrap();
    let clip = list.clips.rect(img_batch.clip).unwrap();
    assert_eq!(clip, [15.0, 15.0, 70.0, 30.0]);
}

/// An element whose clip has collapsed one axis paints no background at all --
/// neither an empty colour fill nor a zero-sized image quad.
#[test]
fn a_background_clipped_away_to_nothing_paints_nothing() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#panel {
  display: flex;
  box-sizing: border-box;
  width: 20px;
  height: 60px;
  border-width: 10px;
  border-style: solid;
  border-color: rgba(0, 0, 255, 1);
  background-color: rgba(255, 0, 0, 1);
  background-image: url("frames/mat.png");
  background-clip: padding-box;
}
</style></head><body><div id="panel"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    assert!(
        !list
            .rect_instances
            .iter()
            .any(|rect| rect.color == RED && rect.border_widths == [0.0; 4]),
        "a background with no room paints nothing: {:?}",
        list.rect_instances
    );
    assert!(
        painted_image_quads(&world).is_empty(),
        "nor does its image: {:?}",
        painted_image_quads(&world)
    );
}

/// `image-rendering` is a sampler policy, so it reaches the batch rather than
/// the instance: nothing about the pixels changes, only how they are read.
#[test]
fn image_rendering_pixelated_binds_the_nearest_sampler() {
    let doc = clipped_doc(
        "border-box",
        r#"background-image: url("frames/mat.png"); image-rendering: pixelated;"#,
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_image_quads(&world);
    assert_eq!(painted.len(), 1, "one backdrop: {painted:?}");
    assert_eq!(painted[0].1, acacia_ui_api::UIImageSampler::Pixelated);
}

/// The initial value is the linear filtering every image had before the
/// property existed, and `auto` spells the same thing.
#[test]
fn an_undeclared_image_rendering_keeps_smooth_filtering() {
    for declared in ["", "image-rendering: auto;"] {
        let doc = clipped_doc(
            "border-box",
            &format!(r#"background-image: url("frames/mat.png"); {declared}"#),
        );
        let (mut world, _entity) = input_canvas(&doc, 200, 200);
        ui_paint_system(&mut world);

        let painted = painted_image_quads(&world);
        assert_eq!(painted.len(), 1, "one backdrop: {painted:?}");
        assert_eq!(
            painted[0].1,
            acacia_ui_api::UIImageSampler::Smooth,
            "`{declared}` filters smoothly"
        );
    }
}

/// One image sampled two ways is two batches over one upload: the sampler is
/// part of what a batch binds, so a shared source cannot coalesce across a
/// change of policy.
#[test]
fn one_source_sampled_two_ways_does_not_coalesce() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
div {
  display: flex;
  width: 40px;
  height: 40px;
  background-image: url("frames/mat.png");
}
#crisp { image-rendering: pixelated; }
</style></head><body><div id="soft"></div><div id="crisp"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_image_quads(&world);
    assert_eq!(
        painted.iter().map(|(_, s)| *s).collect::<Vec<_>>(),
        vec![
            acacia_ui_api::UIImageSampler::Smooth,
            acacia_ui_api::UIImageSampler::Pixelated,
        ],
    );
    let batches = world
        .resource::<UIDrawList>()
        .batches
        .iter()
        .filter(|batch| batch.kind == BatchKind::Image)
        .count();
    assert_eq!(batches, 2, "one source, two policies, two batches");
}

/// A gradient cut to the content box is the only thing cut there: the border
/// drawn after it is drawn under the clip the fill before it was.
#[test]
fn a_clipped_gradient_leaves_its_clip_behind_it() {
    let doc = clipped_doc(
        "content-box",
        &format!("border-radius: 0; background-image: {TO_RIGHT};"),
    );
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let gradient = list
        .batches
        .iter()
        .find(|batch| batch.kind == BatchKind::Gradient)
        .expect("the gradient draws");
    assert_eq!(
        list.clips.rect(gradient.clip),
        Some([15.0, 15.0, 70.0, 30.0]),
        "the gradient is cut to the content box"
    );
    let clip_of_rects = |ring: bool| {
        list.batches
            .iter()
            .find(|batch| {
                let start = batch.instance_start as usize;
                let end = start + batch.instance_count as usize;
                batch.kind == BatchKind::Rect
                    && list.rect_instances[start..end]
                        .iter()
                        .any(|rect| (rect.border_widths != [0.0; 4]) == ring)
            })
            .map(|batch| batch.clip)
            .expect("the fill and the border both draw")
    };
    assert_eq!(
        clip_of_rects(true),
        clip_of_rects(false),
        "the border is drawn under the clip the fill was"
    );
}

/// Multiple comma-separated background layers paint back-to-front (the last
/// listed layer sits closest to the background colour, and layer 0 paints on
/// top), with each layer clipping and positioning to its own entry and the
/// background colour clipping to the bottom-most layer's `background-clip`.
#[test]
fn multiple_background_layers_paint_back_to_front_with_per_layer_clip() {
    let doc = panels_doc(&format!(
        r#"<div style="
            width: 80px;
            height: 40px;
            padding: 5px;
            border: 10px solid transparent;
            border-radius: 0;
            background-color: rgb(10, 20, 30);
            background-image: {TO_RIGHT}, url('icons/top.png'), linear-gradient(to bottom, rgb(1, 2, 3), rgb(4, 5, 6));
            background-clip: content-box, padding-box, border-box;
            background-origin: padding-box, padding-box, border-box;
        "></div>"#
    ));
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let batch_order: Vec<(BatchKind, Option<[f32; 4]>)> = list
        .batches
        .iter()
        .filter(|b| matches!(b.kind, BatchKind::Gradient | BatchKind::Image))
        .map(|b| (b.kind, list.clips.rect(b.clip)))
        .collect();
    assert_eq!(
        batch_order,
        vec![
            // Layer 2 (bottom-most): border-box origin & clip -> unclipped quad [0, 0, 80, 40]
            (BatchKind::Gradient, None),
            // Layer 1 (middle): padding-box origin & clip -> image quad [10, 10, 60, 20]
            (BatchKind::Image, None),
            // Layer 0 (top-most): padding-box origin clipped to content-box [15, 15, 50, 10]
            (BatchKind::Gradient, Some([15.0, 15.0, 50.0, 10.0])),
        ]
    );
    assert_eq!(list.gradient_instances[0].position, [0.0, 0.0]);
    assert_eq!(list.gradient_instances[0].size, [80.0, 40.0]);
    assert_eq!(list.image_instances[0].instance.position, [10.0, 10.0]);
    assert_eq!(list.image_instances[0].instance.size, [60.0, 20.0]);
    // The background colour fill matches bottom layer's border-box [0, 0, 80, 40].
    let fill = list
        .rect_instances
        .iter()
        .find(|r| r.border_widths == [0.0; 4])
        .expect("background fill rect");
    assert_eq!(fill.position, [0.0, 0.0]);
    assert_eq!(fill.size, [80.0, 40.0]);
}

/// The `background` shorthand retains every comma-separated layer in
/// back-to-front draw order rather than discarding lower layers.
#[test]
fn background_shorthand_paints_every_layer_back_to_front() {
    let doc = panels_doc(&format!(
        r#"<div style="
            width: 80px;
            height: 40px;
            background: url('icons/top.png') no-repeat center / 20px 20px,
                        {TO_RIGHT} rgb(0, 255, 0);
        "></div>"#
    ));
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let kinds: Vec<BatchKind> = list
        .batches
        .iter()
        .filter(|b| matches!(b.kind, BatchKind::Gradient | BatchKind::Image))
        .map(|b| b.kind)
        .collect();
    assert_eq!(kinds, vec![BatchKind::Gradient, BatchKind::Image]);
}

#[test]
fn a_gradient_aligned_on_one_axis_and_shifted_on_the_other_still_clips_to_its_box() {
    let doc = panels_doc(&format!(
        r#"<div style="
            width: 100px;
            height: 60px;
            background-image: {TO_RIGHT};
            background-size: 100% 100%;
            background-position: 0px 20px;
            background-repeat: no-repeat;
        "></div>"#
    ));
    let (mut world, _entity) = input_canvas(&doc, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let grad_batch = list
        .batches
        .iter()
        .find(|batch| batch.kind == BatchKind::Gradient)
        .expect("gradient batch");
    assert_eq!(
        list.clips.rect(grad_batch.clip),
        Some([0.0, 0.0, 100.0, 60.0]),
        "a gradient shifted along one axis must still clip to its background box"
    );
}
