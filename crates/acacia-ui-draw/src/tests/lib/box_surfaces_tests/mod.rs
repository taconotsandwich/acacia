use super::*;
use crate::test_support::{hit_test_alpha, vector_image};

#[test]
fn percent_padding_resolves_all_sides_against_containing_block_width() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#parent { width: 200px; height: 40px; }
#child {
  width: 100px;
  height: 100px;
  box-sizing: border-box;
  padding: 10%;
  background-color: #ff0000;
  background-clip: content-box;
}
</style></head><body><div id="parent"><div id="child"></div></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 240, 140);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let fill = list
        .rect_instances
        .iter()
        .find(|r| r.border_widths == [0.0; 4] && r.color == [1.0, 0.0, 0.0, 1.0])
        .expect("content-box fill emitted");
    assert_eq!(fill.position, [20.0, 20.0]);
    assert_eq!(fill.size, [60.0, 60.0]);
}

#[test]
fn outset_shadows_precede_background_and_inset_shadows_sit_between_background_and_border() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box {
  width: 80px;
  height: 60px;
  border-width: 4px;
  border-style: solid;
  border-color: #0000ff;
  background-color: #ff0000;
  box-shadow: 2px 2px 4px #000000, inset 0 0 6px #00ff00;
}
</style></head><body><div id="box"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 120, 120);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let kinds: Vec<BatchKind> = list.batches.iter().map(|b| b.kind).collect();
    assert_eq!(
        kinds,
        vec![BatchKind::Shadow, BatchKind::Rect, BatchKind::Shadow, BatchKind::Rect,]
    );
    let b0 = &list.batches[0];
    assert_eq!(list.shadow_instances[b0.instance_start as usize].inset, 0.0);
    let b1 = &list.batches[1];
    assert_eq!(list.rect_instances[b1.instance_start as usize].border_widths, [0.0; 4]);
    let b2 = &list.batches[2];
    assert_eq!(list.shadow_instances[b2.instance_start as usize].inset, 1.0);
    let b3 = &list.batches[3];
    assert_eq!(list.rect_instances[b3.instance_start as usize].border_widths, [4.0; 4]);
}

#[test]
fn elliptical_border_radius_wires_to_img_and_stencils_background() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#pic {
  position: absolute;
  left: 0;
  top: 0;
  width: 200px;
  height: 100px;
  border-radius: 50%;
}
#card {
  position: absolute;
  left: 0;
  top: 110px;
  width: 160px;
  height: 80px;
  border-radius: 40px / 12px;
  background-color: #00ff00;
}
</style></head><body><img id="pic" src="photo.png"><div id="card"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 220, 220);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let img_idx = list
        .image_instances
        .iter()
        .position(|i| matches!(i.placement, UIImagePlacement::Object(_)))
        .expect("object image emitted");
    assert_eq!(
        list.image_corner_radii.get(&img_idx),
        Some(&[[100.0, 50.0]; 4]),
        "50% elliptical border-radius resolves X against width and Y against height"
    );

    let card_batch = list
        .batches
        .iter()
        .find(|b| {
            b.kind == BatchKind::Rect && list.rect_instances[b.instance_start as usize].color == [0.0, 1.0, 0.0, 1.0]
        })
        .expect("card fill batch");
    assert_eq!(
        list.clips.rect(card_batch.clip),
        Some([0.0, 110.0, 160.0, 80.0]),
        "elliptical background fill clips through stencil rounded rect"
    );
}

#[test]
fn content_box_object_fit_frames_img_svg_image_position_and_hit_test_alpha() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#backdrop { position: absolute; left: 0; top: 0; width: 100px; height: 100px; }
#pic {
  position: absolute;
  left: 10px;
  top: 10px;
  box-sizing: border-box;
  width: 80px;
  height: 70px;
  border-width: 10px;
  border-style: solid;
  border-color: #ff0000;
  padding: 5px;
  border-radius: 20px;
  object-fit: contain;
  -acacia-hit-test-alpha: 0.5;
}
</style></head><body><div id="backdrop"><img id="pic" src="strip.png"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 120, 120);
    ui_paint_system(&mut world);
    world.resource_mut::<acacia_ui_paint::UIImageCoverage>().record_rgba8(
        "strip.png",
        4,
        1,
        &hit_test_alpha::fading_strip_rgba8(),
    );
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let img_idx = list
        .image_instances
        .iter()
        .position(|i| matches!(i.placement, UIImagePlacement::Object(_)))
        .expect("img instance");
    let img = &list.image_instances[img_idx];
    // Content box: 10 + 15 = 25, size = (80 - 30) x (70 - 30) = 50 x 40.
    assert_eq!(img.instance.position, [25.0, 25.0]);
    assert_eq!(img.instance.size, [50.0, 40.0]);
    assert_eq!(list.image_corner_radii.get(&img_idx), Some(&[[5.0, 5.0]; 4]));

    // image_position resolves against content-box (50x40), not border-box (80x70).
    let mut metrics = acacia_ui_paint::UIImageMetrics::default();
    let mut resolved = std::collections::HashMap::new();
    resolved.insert(
        UIImageSource::Asset("strip.png".to_owned()),
        acacia_ui_paint::ResolvedUIImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [50.0, 20.0],
        },
    );
    metrics.replace_resolved(&resolved);
    let state = canvas(&world, entity);
    let pic_node = state.query_selector(&world, "#pic").unwrap();
    let pic_id = state.identify(pic_node);
    let offset = state.image_position(&world, pic_id, false, Some(&metrics)).unwrap();
    assert_eq!(offset, [0.0, 10.0]);

    // hit-test-alpha frames inside content-box: pointer in border/padding misses #pic.
    let backdrop_node = state.query_selector(&world, "#backdrop").unwrap();
    assert_eq!(hit_test_canvas_at(&world, &state, [18.0, 45.0]), Some(backdrop_node));
    assert_eq!(hit_test_canvas_at(&world, &state, [30.0, 45.0]), Some(pic_node));
    assert_eq!(hit_test_canvas_at(&world, &state, [70.0, 45.0]), Some(backdrop_node));

    // SVG vector image with border+padding also frames inside content-box.
    let svg_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#svg {
  display: block;
  box-sizing: border-box;
  width: 80px;
  height: 60px;
  border-width: 10px;
  border-style: solid;
  border-color: #000000;
  padding: 5px;
  object-fit: fill;
}
</style></head><body><img id="svg" src="assets/icon.svg"></body></html>"#;
    let drawing = vector_image::square([0.0, 0.5, 1.0, 1.0]);
    let (mut svg_world, _) = input_canvas(svg_doc, 100, 100);
    let (server, _held) = vector_image::served(&drawing);
    svg_world.insert_resource(server);
    ui_paint_system(&mut svg_world);
    let bounds = vector_image::solid_bounds(&svg_world, [0.0, 0.5, 1.0, 1.0]);
    assert_eq!(bounds, [15.0, 15.0, 65.0, 45.0]);
}

#[test]
fn background_origin_vs_background_clip_projects_and_clips_gradients() {
    let default_origin_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box {
  box-sizing: border-box;
  width: 100px;
  height: 60px;
  border-width: 10px;
  border-style: solid;
  border-color: rgba(0, 0, 255, 0.5);
  padding: 5px;
  background-image: linear-gradient(to right, rgb(255, 0, 0), rgb(0, 255, 0));
}
</style></head><body><div id="box"></div></body></html>"#;
    let (mut world, _) = input_canvas(default_origin_doc, 120, 80);
    ui_paint_system(&mut world);
    let list = world.resource::<UIDrawList>();
    assert_eq!(list.gradient_instances.len(), 1);
    let grad = &list.gradient_instances[0];
    assert_eq!(grad.position, [0.0, 0.0]);
    assert_eq!(grad.size, [100.0, 60.0]);
    // Stops for padding-box [10..90] sit at 0.1 and 0.9 of the 100px border-box.
    let stop_start = grad.stop_start as usize;
    let stops = &list.gradient_stops[stop_start..stop_start + grad.stop_count as usize];
    assert!(stops.iter().any(|s| (s.offset - 0.1).abs() < 1e-4));
    assert!(stops.iter().any(|s| (s.offset - 0.9).abs() < 1e-4));

    let border_to_content_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box {
  box-sizing: border-box;
  width: 100px;
  height: 60px;
  border-width: 10px;
  border-style: solid;
  border-color: #0000ff;
  padding: 5px;
  background-origin: border-box;
  background-clip: content-box;
  background-image: linear-gradient(to right, rgb(255, 0, 0), rgb(0, 255, 0));
}
</style></head><body><div id="box"></div></body></html>"#;
    let (mut world, _) = input_canvas(border_to_content_doc, 120, 80);
    ui_paint_system(&mut world);
    let list = world.resource::<UIDrawList>();
    assert_eq!(list.gradient_instances[0].position, [0.0, 0.0]);
    assert_eq!(list.gradient_instances[0].size, [100.0, 60.0]);
    let grad_batch = list
        .batches
        .iter()
        .find(|b| b.kind == BatchKind::Gradient)
        .expect("gradient batch");
    assert_eq!(list.clips.rect(grad_batch.clip), Some([15.0, 15.0, 70.0, 30.0]));
}

/// A shadow whose negative spread shuts one axis of the box has no shape and
/// casts nothing, and the shadow beside it keeps its own shape: the border
/// box moved by its own offset, cut out of the border box itself.
#[test]
fn a_shadow_spread_shut_on_one_axis_casts_nothing() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#box { position: absolute; left: 20px; top: 10px; width: 10px; height: 40px;
  box-shadow: 4px 0 0 0 #0000ff, 0 0 0 -8px #ff0000; }
</style></head><body><div id="box"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 120, 120);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    assert_eq!(
        list.shadow_instances.len(),
        1,
        "only the blue shadow has a shape: {:?}",
        list.shadow_instances
    );
    assert_eq!(list.shadow_instances[0].color, [0.0, 0.0, 1.0, 1.0]);
    let extra = list.shadow_extras.get(&0).expect("the shadow states its shape");
    assert_eq!(extra.shape_rect, [24.0, 10.0, 10.0, 40.0], "the border box, 4px right");
    assert_eq!(extra.clip_rect, [20.0, 10.0, 10.0, 40.0], "cut out of the border box");
}

/// An inset shadow is drawn once, inside the padding box after the
/// background, and not again among the outset shadows behind it.
#[test]
fn an_inset_shadow_is_drawn_once_after_the_background() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box { width: 80px; height: 60px; background-color: #ff0000; box-shadow: inset 0 0 6px #00ff00; }
</style></head><body><div id="box"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 120, 120);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let kinds: Vec<BatchKind> = list.batches.iter().map(|batch| batch.kind).collect();
    assert_eq!(kinds, vec![BatchKind::Rect, BatchKind::Shadow]);
    assert_eq!(list.shadow_instances.len(), 1, "{:?}", list.shadow_instances);
}

#[test]
fn outset_shadow_expansion_adds_spread_and_blur_falloff() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box { width: 80px; height: 60px; box-shadow: 0 0 4px 2px #0000ff; }
</style></head><body><div id="box"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 160, 160);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    assert_eq!(list.shadow_instances.len(), 1);
    let shadow = list.shadow_instances[0];
    assert_eq!(shadow.position, [-8.0, -8.0]);
    assert_eq!(shadow.size, [96.0, 76.0]);
}

#[test]
fn inset_shadow_extra_shifts_shape_inward_by_spread() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#box { position: absolute; left: 20px; top: 10px; width: 80px; height: 60px;
  box-shadow: inset 3px 2px 6px 5px #00ff00; }
</style></head><body><div id="box"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 160, 160);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    assert_eq!(list.shadow_instances.len(), 1);
    let extra = list.shadow_extras.get(&0).expect("inset shadow extra");
    assert_eq!(extra.shape_rect, [28.0, 17.0, 70.0, 50.0]);
    assert_eq!(extra.clip_rect, [20.0, 10.0, 80.0, 60.0]);
}

#[test]
fn multi_fragment_inline_outset_shadow_recovers_fragment_bounds_on_replay() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#wrap { display: block; width: 90px; font-size: 16px; line-height: 20px; }
#tag { box-shadow: 0 0 4px #000000; }
</style></head><body><div id="wrap"><span id="tag">first second third fourth</span></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    assert!(
        list.shadow_instances.len() >= 2,
        "wrapping inline span emits one shadow per line fragment: {:?}",
        list.shadow_instances
    );
    for (idx, shadow) in list.shadow_instances.iter().enumerate() {
        let extra = list.shadow_extras.get(&idx).expect("fragment shadow extra");
        assert!(
            (extra.clip_rect[0] - (shadow.position[0] + 6.0)).abs() < 1e-4,
            "fragment {idx} clip x {} should recover 6px blur expansion from {}",
            extra.clip_rect[0],
            shadow.position[0]
        );
        assert!(
            (extra.clip_rect[2] - (shadow.size[0] - 12.0)).abs() < 1e-4,
            "fragment {idx} clip width {} should recover 12px blur expansion from {}",
            extra.clip_rect[2],
            shadow.size[0]
        );
    }
}
