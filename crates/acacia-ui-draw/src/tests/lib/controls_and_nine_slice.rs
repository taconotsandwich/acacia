fn approx(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-4, "expected {b}, got {a}");
}

fn approx_pt(a: [f32; 2], b: [f32; 2]) {
    approx(a[0], b[0]);
    approx(a[1], b[1]);
}

/// A `BorderImage` with uniform pixel slices and `auto` widths (so the
/// destination edge widths equal the pixel slice values).
fn border_image_px(source: &str, slice_px: f32, fill: bool) -> acacia_ui_style::BorderImage {
    use acacia_ui_style::{BorderImageSliceValue, BorderImageWidthValue, Sides};
    acacia_ui_style::BorderImage {
        source: source.to_string(),
        slice: Sides::all(BorderImageSliceValue::Number(slice_px)),
        fill,
        width: Sides::all(BorderImageWidthValue::Auto),
    }
}

#[test]
fn build_nine_slice_emits_row_major_grid() {
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 10.0, true);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 1.0);

    assert_eq!(geo.key, "panel.png");
    // Pixel slices are carried verbatim into the source descriptor.
    assert_eq!(geo.source.slices, [10.0, 10.0, 10.0, 10.0]);
    assert_eq!(geo.source.percent, [false, false, false, false]);

    // Row-major destination rects for xs=[0,10,90,100], ys=[0,10,70,80].
    let q = &geo.quads;
    approx_pt(q[0].position, [0.0, 0.0]);
    approx_pt(q[0].size, [10.0, 10.0]);
    approx_pt(q[1].position, [10.0, 0.0]);
    approx_pt(q[1].size, [80.0, 10.0]);
    approx_pt(q[2].position, [90.0, 0.0]);
    approx_pt(q[2].size, [10.0, 10.0]);
    approx_pt(q[3].position, [0.0, 10.0]);
    approx_pt(q[3].size, [10.0, 60.0]);
    // center (fill = true) is painted
    approx_pt(q[4].position, [10.0, 10.0]);
    approx_pt(q[4].size, [80.0, 60.0]);
    approx_pt(q[5].position, [90.0, 10.0]);
    approx_pt(q[5].size, [10.0, 60.0]);
    approx_pt(q[6].position, [0.0, 70.0]);
    approx_pt(q[6].size, [10.0, 10.0]);
    approx_pt(q[7].position, [10.0, 70.0]);
    approx_pt(q[7].size, [80.0, 10.0]);
    approx_pt(q[8].position, [90.0, 70.0]);
    approx_pt(q[8].size, [10.0, 10.0]);
}

#[test]
fn build_nine_slice_omits_center_without_fill() {
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 10.0, false);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 1.0);

    // Center still positioned, but zero-sized so it draws nothing.
    approx_pt(geo.quads[4].position, [10.0, 10.0]);
    approx_pt(geo.quads[4].size, [0.0, 0.0]);
    // Edges/corners unaffected by the missing fill.
    approx_pt(geo.quads[1].size, [80.0, 10.0]);
    approx_pt(geo.quads[3].size, [10.0, 60.0]);
}

#[test]
fn build_nine_slice_shrinks_overlapping_edges() {
    // 10x10 element with 8px slices per side: opposite edges (8 + 8 = 16)
    // exceed the 10px extent, so each is scaled by 10/16 = 0.625 -> 5px.
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 8.0, true);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 10.0, 10.0, 1.0);

    // Corners shrink to 5x5; the middle band collapses to zero.
    approx_pt(geo.quads[0].size, [5.0, 5.0]);
    approx_pt(geo.quads[8].size, [5.0, 5.0]);
    // Top-center: middle column width = xs[2]-xs[1] = 5-5 = 0.
    approx(geo.quads[1].size[0], 0.0);
    approx(geo.quads[1].size[1], 5.0);
    // Bottom-right corner starts at (5, 5).
    approx_pt(geo.quads[8].position, [5.0, 5.0]);
    // Source descriptor is unchanged by destination reduction.
    assert_eq!(geo.source.slices, [8.0, 8.0, 8.0, 8.0]);
}

#[test]
fn build_nine_slice_corner_sizes_are_resize_invariant() {
    // Corner destination sizes depend only on the (pixel) slice widths, not on
    // the element size -- the whole point of nine-slice. Resizing the element
    // must leave the four corner quads identical.
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 12.0, true);
    let small = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 1.0);
    let large = build_nine_slice(&bi, &style, 0.0, 0.0, 240.0, 160.0, 1.0);

    for &corner in &[0usize, 2, 6, 8] {
        approx_pt(small.quads[corner].size, [12.0, 12.0]);
        approx_pt(large.quads[corner].size, [12.0, 12.0]);
    }
    // Edges do stretch with the element.
    approx(small.quads[1].size[0], 76.0); // 100 - 12 - 12
    approx(large.quads[1].size[0], 216.0); // 240 - 12 - 12
}

#[test]
fn build_nine_slice_propagates_opacity_to_quads() {
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 10.0, true);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 0.5);
    for q in &geo.quads {
        approx(q.color[3], 0.5);
    }
}

#[test]
fn border_image_emits_nine_slice_quads_for_positive_width_box() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box {
  width: 100px;
  height: 80px;
  border-width: 10px;
  border-style: solid;
  border-image: url("panel.png") 10 fill / 10px;
}
</style></head><body><div id="box"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 160, 160);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let quad_count: u32 = list
        .batches
        .iter()
        .filter(|batch| {
            batch.kind == BatchKind::Image
                && batch
                    .image_source
                    .as_ref()
                    .and_then(|source| source.asset_key())
                    == Some("panel.png")
        })
        .map(|batch| batch.instance_count)
        .sum();
    assert_eq!(
        quad_count,
        9,
        "positive-width box with border-image must emit nine-slice quads: {:?}",
        list.batches
    );
}
