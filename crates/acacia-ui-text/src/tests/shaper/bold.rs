use super::*;

fn at_weight(text: &str, weight: u16, width: f32) -> ShapedText {
    let mut fonts = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fonts, 24.0, 30.0);
    shaper.shape(
        &mut fonts,
        &verbatim(text),
        TextAttributes {
            weight: Some(weight),
            ..TextAttributes::default()
        },
        width,
    )
}

#[test]
fn synthetic_bold_adds_one_constant_to_each_glyph_advance() {
    let regular = at_weight("iW.m", 400, f32::INFINITY);
    let bold = at_weight("iW.m", 700, f32::INFINITY);
    let medium = at_weight("iW.m", 500, f32::INFINITY);
    let regular = &regular.lines[0].glyphs;
    let bold = &bold.lines[0].glyphs;
    assert_eq!(regular.len(), 4);
    assert_eq!(bold.len(), regular.len());
    for (index, (regular, bold)) in regular.iter().zip(bold).enumerate() {
        assert_eq!(regular.glyph_id, bold.glyph_id);
        assert!(
            (bold.advance_width - regular.advance_width - 1.0).abs() < 0.001,
            "glyph {index}: regular={}, bold={}",
            regular.advance_width,
            bold.advance_width
        );
        assert!((bold.layout_x - regular.layout_x - index as f32).abs() < 0.001);
        assert_eq!(bold.x - regular.x, index as f32);
        assert_eq!(
            medium.lines[0].glyphs[index].advance_width,
            regular.advance_width
        );
    }
}

#[test]
fn synthetic_bold_growth_participates_in_line_breaking() {
    let regular = at_weight("iii WWW", 400, f32::INFINITY);
    let width = regular.width + 2.0;
    assert_eq!(at_weight("iii WWW", 400, width).lines.len(), 1);
    assert_eq!(at_weight("iii WWW", 700, width).lines.len(), 2);
}

#[test]
fn synthetic_bold_keeps_the_left_bearing_of_narrow_and_wide_glyphs() {
    let mut fonts = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fonts, 48.0, 60.0);
    let mut atlas = crate::GlyphAtlas::new();
    for text in ["i", "H", "m"] {
        let mut placements = Vec::new();
        let mut ink = Vec::new();
        for weight in [400, 700] {
            let shaped = shaper.shape(
                &mut fonts,
                &verbatim(text),
                TextAttributes {
                    weight: Some(weight),
                    ..TextAttributes::default()
                },
                f32::INFINITY,
            );
            let glyph = &shaped.lines[0].glyphs[0];
            let (key, cache_key) = glyph.raster_keys(1.0);
            let region = atlas.get_or_insert(&mut fonts, key, cache_key).unwrap();
            assert!(region.width > 0);
            assert_eq!(region.fallback, None);
            placements.push((glyph.x, region.left));
            let mut alpha = 0u64;
            for y in region.y..region.y + region.height {
                let start = usize::from(y) * atlas.width() as usize + usize::from(region.x);
                alpha += atlas.data()[start..start + usize::from(region.width)]
                    .iter()
                    .map(|value| u64::from(*value))
                    .sum::<u64>();
            }
            ink.push(alpha);
        }
        assert_eq!(placements[0], placements[1], "bearing of {text}");
        assert!(ink[1] > ink[0], "{text} must thicken: {ink:?}");
    }
}

#[test]
fn mixed_weights_and_sizes_grow_only_the_emboldened_advances_once() {
    let mut fonts = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fonts, 24.0, 30.0);
    let text = verbatim("iW");
    let spans: Vec<_> = [(400, 24.0), (700, 24.0), (700, 48.0)]
        .into_iter()
        .enumerate()
        .map(|(metadata, (weight, font_size))| ShapingSpan {
            text: &text,
            family: None,
            font_size,
            line_height: font_size * 1.25,
            weight,
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata,
        })
        .collect();
    for _ in 0..3 {
        let shaped = shaper.shape_rich(
            &mut fonts,
            &spans,
            BreakPolicy::default(),
            Direction::Auto,
            LineOverflow::Clip,
            f32::INFINITY,
        );
        let glyphs = &shaped.lines[0].glyphs;
        assert_eq!(glyphs.len(), 6);
        for index in 0..2 {
            let regular = glyphs[index].advance_width;
            assert!((glyphs[index + 2].advance_width - regular - 1.0).abs() < 0.001);
            assert!((glyphs[index + 4].advance_width - regular * 2.0 - 2.0).abs() < 0.001);
        }
    }
}

#[test]
fn an_emboldened_ellipsis_uses_the_same_advance_as_the_text_it_ends() {
    let mut fonts = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fonts, 24.0, 30.0);
    let advance = at_weight("i", 700, f32::INFINITY).lines[0].glyphs[0].advance_width;
    let width = advance * 3.0 + 0.01;
    let shaped = shaper.shape(
        &mut fonts,
        &verbatim("iiiiiiii"),
        TextAttributes {
            weight: Some(700),
            overflow: LineOverflow::Ellipsis { width },
            ..TextAttributes::default()
        },
        f32::INFINITY,
    );
    let glyphs = &shaped.lines[0].glyphs;
    assert_eq!(glyphs.len(), 3);
    assert!(
        glyphs
            .iter()
            .all(|glyph| (glyph.advance_width - advance).abs() < 0.001)
    );
    assert_eq!(glyphs.last().unwrap().source_end, 8);
    assert!(shaped.width <= width);
}

#[test]
fn emboldening_preserves_zero_advances_and_grows_spaces_once() {
    let regular = at_weight("m\u{0308} i", 400, f32::INFINITY);
    let bold = at_weight("m\u{0308} i", 700, f32::INFINITY);
    let regular = &regular.lines[0].glyphs;
    let bold = &bold.lines[0].glyphs;
    assert_eq!(regular.len(), bold.len());
    assert!(regular.iter().any(|glyph| glyph.advance_width == 0.0));
    for (regular, bold) in regular.iter().zip(bold) {
        let growth = if regular.advance_width == 0.0 {
            0.0
        } else {
            1.0
        };
        assert!((bold.advance_width - regular.advance_width - growth).abs() < 0.001);
    }
}
