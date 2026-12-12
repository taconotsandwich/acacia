use super::*;

pub(crate) fn stroked_canvas(css: &str) -> (World, acacia_core::Entity) {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ margin: 0; }}",
            "div {{ color: #ff0000; font-size: 32px; line-height: 40px; {} }}",
            "#t.wide {{ -webkit-text-stroke-width: 6px; }}",
            "#t.zero {{ -webkit-text-stroke-width: 0px; }}",
            "</style>",
            "<div id=\"t\">Ag</div>"
        ),
        css
    );
    let (mut world, entity) = input_canvas(&html, 320, 160);
    ui_paint_system(&mut world);
    (world, entity)
}

pub(crate) fn painted_glyphs(world: &World) -> Vec<acacia_ui_paint::UiTextInstance> {
    world.resource::<UiDrawList>().text_instances.clone()
}

pub(crate) const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
pub(crate) const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

pub(crate) fn edges(quad: &acacia_ui_paint::UiTextInstance) -> [f32; 4] {
    [
        quad.position[0],
        quad.position[1],
        quad.position[0] + quad.size[0],
        quad.position[1] + quad.size[1],
    ]
}

pub fn a_stroke_paints_over_every_fill_and_reaches_past_it() {
    let (world, _) = stroked_canvas("-webkit-text-stroke: 4px #00ff00;");
    let quads = painted_glyphs(&world);
    assert_eq!(quads.len(), 4, "a fill and a stroke per glyph: {quads:?}");
    let (fills, strokes) = quads.split_at(2);
    assert!(fills.iter().all(|quad| quad.color == RED), "{fills:?}");
    assert!(strokes.iter().all(|quad| quad.color == GREEN), "{strokes:?}");
    for (fill, stroke) in fills.iter().zip(strokes) {
        let [fl, ft, fr, fb] = edges(fill);
        let [sl, st, sr, sb] = edges(stroke);
        assert!(
            sl < fl && st < ft && sr > fr && sb > fb,
            "the stroke reaches past the fill on every side: {stroke:?} around {fill:?}"
        );
        assert_ne!(stroke.uv_min, fill.uv_min, "the stroke is its own bitmap");
    }
}
