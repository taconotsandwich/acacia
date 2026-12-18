//! What a `TextRenderer` paints into the world-space list: one entry per
//! label, holding a glyph quad for every glyph its line shaped, each set where
//! its pen stood on that line's baseline.

use super::*;
use acacia_ui_mount::text_renderer::TextRenderer;

/// One world label as painted: the glyph quads its entry draws, each with the
/// baseline it states, and the size the label was laid out at.
struct PaintedLabel {
    glyphs: Vec<(acacia_ui_paint::UITextInstance, f32)>,
    layout_size: [f32; 2],
}

/// Paint a frame holding one 24px world label reading `text`.
fn painted_label(text: &str) -> PaintedLabel {
    let (mut world, _) = input_canvas("<!DOCTYPE html><html><body></body></html>", 200, 100);
    world.register_component::<TextRenderer>("TextRenderer");
    let label = world.spawn();
    world.add_component(
        label,
        TextRenderer {
            text: text.to_string(),
            font_size: 24.0,
            ..Default::default()
        },
    );
    ui_paint_system(&mut world);

    let entries = world.resource::<UIWorldSpaceDrawList>();
    let entry = entries
        .entries
        .iter()
        .find(|entry| entry.world_placement == Some(label))
        .expect("the label draws an entry of its own");
    let list = world.resource::<UIDrawList>();
    let glyphs = list.batches[entry.batch_start..entry.batch_start + entry.batch_count]
        .iter()
        .filter(|batch| batch.kind == BatchKind::Text)
        .flat_map(|batch| batch.instance_start as usize..(batch.instance_start + batch.instance_count) as usize)
        .map(|index| {
            let baseline = list
                .text_baselines
                .get(&index)
                .copied()
                .expect("every world glyph states its baseline");
            (list.text_instances[index], baseline)
        })
        .collect();
    PaintedLabel {
        glyphs,
        layout_size: entry.layout_size,
    }
}

/// Letters of different heights stand on one baseline: each quad starts
/// above it and reaches down to it, `E`, `a`, `r` and `l` end together on it
/// whatever their height, `y` hangs below them, and the short `a` starts lower
/// than the capital `E`.
#[test]
fn world_glyphs_of_different_heights_stand_on_one_baseline() {
    let glyphs = painted_label("Early").glyphs;
    assert_eq!(glyphs.len(), 5, "one quad per letter: {glyphs:?}");
    for (quad, baseline) in &glyphs {
        let top = quad.position[1];
        let bottom = top + quad.size[1];
        assert!(
            top < *baseline && bottom >= baseline - 1.0,
            "a glyph from {top} to {bottom} misses the baseline at {baseline}"
        );
    }
    let top = |index: usize| glyphs[index].0.position[1];
    let bottom = |index: usize| top(index) + glyphs[index].0.size[1];
    for letter in [1, 2, 3] {
        assert!(
            (bottom(letter) - bottom(0)).abs() <= 1.0,
            "letter {letter} ends at {}, the E at {}",
            bottom(letter),
            bottom(0)
        );
    }
    assert!(bottom(4) > bottom(0) + 2.0, "the y hangs below the line: {glyphs:?}");
    assert!(top(1) > top(0) + 2.0, "the a starts below the top of the E: {glyphs:?}");
}

/// Two of one letter are one bitmap drawn twice, one advance apart, and the
/// line they make is two advances wide: the second quad starts half the
/// label's width after the first.
#[test]
fn a_repeated_world_glyph_is_drawn_one_advance_further_on() {
    let label = painted_label("EE");
    let [(first, _), (second, _)] = label.glyphs[..] else {
        panic!("one quad per letter: {:?}", label.glyphs);
    };
    assert_eq!(first.size, second.size, "the same bitmap twice");
    assert_eq!(first.position[1], second.position[1], "on the same line");
    let step = second.position[0] - first.position[0];
    assert!(
        (step - label.layout_size[0] / 2.0).abs() < 0.5,
        "the second E is {step} on from the first along a line {} wide",
        label.layout_size[0]
    );
}
