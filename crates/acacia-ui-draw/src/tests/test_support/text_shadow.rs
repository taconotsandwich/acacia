use super::*;

/// A blurred shadow is what `drop-shadow()` draws beneath the glyphs: they go
/// in a layer of their own composited through that effect, and are drawn once.
pub fn a_blurred_shadow_is_the_drop_shadow_of_a_layer_holding_the_glyphs() {
    let world = shadowed_canvas("Ag", "text-shadow: 2px 3px 8px #00ff00;");
    let draw_list = world.resource::<UiDrawList>();
    assert_eq!(
        only_chain(&draw_list),
        vec![UiEffect::DropShadow {
            offset: [2.0, 3.0],
            deviation: 4.0,
            color: GREEN,
        }],
        "an 8px radius blurs by a 4px deviation, as drop-shadow() does"
    );
    let quads = &draw_list.text_instances;
    assert_eq!(quads.len(), 2, "no hard copy, one quad per glyph: {quads:?}");
    assert!(quads.iter().all(|quad| quad.color == RED), "{quads:?}");

    let layer = draw_list.layers.resolve_order().next().expect("one layer resolves");
    assert_eq!(
        draw_list.layers.reach(layer),
        15.0,
        "three pixels to where the shadow lands, three deviations beyond"
    );
    let held = &draw_list.batches[draw_list.layers.batches(layer)];
    assert!(
        !held.is_empty() && held.iter().all(|batch| batch.kind == BatchKind::Text),
        "the layer holds the glyphs alone: {held:?}"
    );
    let [x0, y0, x1, y1] = quads
        .iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |[x0, y0, x1, y1], quad| {
            [
                x0.min(quad.position[0]),
                y0.min(quad.position[1]),
                x1.max(quad.position[0] + quad.size[0]),
                y1.max(quad.position[1] + quad.size[1]),
            ]
        });
    assert_layer_rect(draw_list.layers.content(layer), [x0, y0, x1 - x0, y1 - y0]);
}

/// Paint one canvas holding a single red 32px `div` reading `text` under `css`.
pub(crate) fn shadowed_canvas(text: &str, css: &str) -> World {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ margin: 0; }}",
            "div {{ color: #ff0000; font-size: 32px; line-height: 40px; {} }}",
            "</style>",
            "<div>{}</div>"
        ),
        css, text
    );
    let (mut world, _) = input_canvas(&html, 320, 160);
    ui_paint_system(&mut world);
    world
}

/// Transparent and translucent text with a blurred `text-shadow` emit an
/// opaque shifted caster layer blurred independently of foreground alpha, so
/// `color: transparent` still casts its full shadow.
pub fn a_transparent_blurred_shadow_casts_through_a_shadow_only_layer() {
    let transparent = shadowed_canvas("Ag", "color: transparent; text-shadow: 2px 3px 8px #00ff00;");
    let draw_list = transparent.resource::<UiDrawList>();
    let chains: Vec<_> = draw_list.layers.chains().collect();
    assert_eq!(chains.len(), 1);
    let (layer, chain) = chains[0];
    assert_eq!(chain, [UiEffect::Blur(4.0)]);
    let batch_count: u32 = draw_list.batches[draw_list.layers.batches(layer)]
        .iter()
        .map(|batch| batch.instance_count)
        .sum();
    assert_eq!(batch_count, 2);
    assert_eq!(draw_list.text_instances.len(), 2);
    assert!(draw_list.text_instances.iter().all(|quad| quad.color == GREEN));

    let translucent = shadowed_canvas(
        "Ag",
        "color: rgba(255, 0, 0, 0.5); text-shadow: 2px 3px 8px rgba(0, 255, 0, 0.5);",
    );
    let draw_list = translucent.resource::<UiDrawList>();
    let chains: Vec<_> = draw_list.layers.chains().collect();
    assert_eq!(chains.len(), 1);
    let (layer, chain) = chains[0];
    assert_eq!(
        chain,
        [
            UiEffect::Blur(4.0),
            UiEffect::ColorMatrix(acacia_ui_paint::UiColorMatrix::opacity(0.5)),
        ]
    );
    let batch_count: u32 = draw_list.batches[draw_list.layers.batches(layer)]
        .iter()
        .map(|batch| batch.instance_count)
        .sum();
    assert_eq!(batch_count, 2);
    assert_eq!(draw_list.text_instances.len(), 4);
    assert_eq!(draw_list.text_instances[0].color, GREEN);
    assert!((draw_list.text_instances[2].color[3] - 0.5).abs() < 1e-5);
}

pub(crate) fn painted_glyphs(world: &World) -> Vec<acacia_ui_paint::UiTextInstance> {
    world.resource::<UiDrawList>().text_instances.clone()
}

pub(crate) fn assert_cast(
    shadow: &acacia_ui_paint::UiTextInstance,
    cast: &acacia_ui_paint::UiTextInstance,
    (dx, dy): (f32, f32),
) {
    let moved = [
        shadow.position[0] - cast.position[0],
        shadow.position[1] - cast.position[1],
    ];
    assert!(
        (moved[0] - dx).abs() < 1e-3 && (moved[1] - dy).abs() < 1e-3,
        "the shadow sits ({dx}, {dy}) from what casts it: {shadow:?} from {cast:?}"
    );
    assert_eq!(shadow.size, cast.size);
    assert_eq!(shadow.uv_min, cast.uv_min, "the shadow reuses the bitmap");
    assert_eq!(shadow.uv_max, cast.uv_max);
}

/// A hard shadow is every glyph's bitmap again, moved by its offset and drawn first.
pub fn a_shadow_is_every_glyph_again_moved_and_drawn_first() {
    let quads = painted_glyphs(&shadowed_canvas("Ag", "text-shadow: 2px 3px #00ff00;"));
    assert_eq!(quads.len(), 4, "a shadow and a fill per glyph: {quads:?}");
    let (shadows, fills) = quads.split_at(2);
    assert!(shadows.iter().all(|quad| quad.color == GREEN), "{shadows:?}");
    assert!(fills.iter().all(|quad| quad.color == RED), "{fills:?}");
    for (shadow, fill) in shadows.iter().zip(fills) {
        assert_cast(shadow, fill, (2.0, 3.0));
    }
}

pub(crate) const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

pub(crate) const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
