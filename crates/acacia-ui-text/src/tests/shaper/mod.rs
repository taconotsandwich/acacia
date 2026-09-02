use super::*;
use crate::font_system::FontSystem;
use crate::preparation::{prepare_inline_fragments, InlineFragment, InlinePreparation};

fn verbatim(text: &str) -> PreparedText {
    PreparedText::verbatim(text)
}

#[cfg(feature = "embedded-font")]
#[test]
fn shape_hello_world() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let shaped = shaper.shape(
        &mut fs,
        &verbatim("Hello World"),
        TextAttributes::default(),
        500.0,
    );

    assert!(!shaped.lines.is_empty(), "should produce at least one line");

    let total_glyphs: usize = shaped.lines.iter().map(|l| l.glyphs.len()).sum();
    assert!(total_glyphs > 0, "should produce glyphs");
    assert!(shaped.width > 0.0, "shaped text should have positive width");
    assert!(
        shaped.height > 0.0,
        "shaped text should have positive height"
    );
}

#[cfg(feature = "embedded-font")]
#[test]
fn reshaping_different_text_produces_different_result() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let shaped_a = shaper.shape(
        &mut fs,
        &verbatim("Hello"),
        TextAttributes::default(),
        500.0,
    );
    let shaped_b = shaper.shape(
        &mut fs,
        &verbatim("World!"),
        TextAttributes::default(),
        500.0,
    );

    let glyphs_a: usize = shaped_a.lines.iter().map(|l| l.glyphs.len()).sum();
    let glyphs_b: usize = shaped_b.lines.iter().map(|l| l.glyphs.len()).sum();

    // "Hello" and "World!" have different character counts, so glyph counts
    // or widths should differ.
    let differs = glyphs_a != glyphs_b || (shaped_a.width - shaped_b.width).abs() > 0.01;
    assert!(
        differs,
        "different text should produce different shaped output"
    );
}

#[cfg(feature = "embedded-font")]
#[test]
fn shaping_preserves_utf8_clusters_and_bidirectional_levels() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let accented = shaper.shape(&mut fs, &verbatim("é"), TextAttributes::default(), 500.0);
    let glyph = accented.lines[0]
        .glyphs
        .first()
        .expect("accented character should shape");
    assert_eq!((glyph.source_start, glyph.source_end), (0, "é".len()));
    assert!(!glyph.is_rtl());

    let rtl = shaper.shape(&mut fs, &verbatim("אב"), TextAttributes::default(), 500.0);
    assert!(rtl.lines[0].rtl);
    assert_eq!(rtl.lines[0].source_line, 0);
    assert!(rtl.lines[0].glyphs.iter().all(ShapedGlyph::is_rtl));
    assert!(rtl.lines[0]
        .glyphs
        .iter()
        .all(|glyph| glyph.source_start < glyph.source_end));
}

#[cfg(feature = "embedded-font")]
#[test]
fn rich_shaping_preserves_span_metadata() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let left = verbatim("left");
    let right = verbatim("right");
    let spans = [
        ShapingSpan {
            text: &left,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            letter_spacing: 0.0,
            metadata: 7,
        },
        ShapingSpan {
            text: &right,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 700,
            letter_spacing: 0.0,
            metadata: 9,
        },
    ];

    let shaped = shaper.shape_rich(&mut fs, &spans, 500.0);
    let metadata: Vec<usize> = shaped
        .lines
        .iter()
        .flat_map(|line| line.glyphs.iter().map(|glyph| glyph.metadata))
        .collect();
    assert!(metadata.contains(&7));
    assert!(metadata.contains(&9));
}

#[cfg(feature = "embedded-font")]
#[test]
fn shaping_reports_exhausted_font_fallback_once_per_cluster() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let text = "\u{10ffff}";
    let first = shaper.shape(&mut fs, &verbatim(text), TextAttributes::default(), 500.0);
    assert!(first
        .lines
        .iter()
        .flat_map(|line| &line.glyphs)
        .any(|glyph| glyph.glyph_id == 0));
    assert_eq!(fs.reported_missing_glyph_count(), 1);

    let _ = shaper.shape(&mut fs, &verbatim(text), TextAttributes::default(), 500.0);
    assert_eq!(fs.reported_missing_glyph_count(), 1);
}

#[cfg(not(feature = "embedded-font"))]
#[test]
fn shaping_without_faces_degrades_gracefully() {
    let mut fs = FontSystem::new();
    assert_eq!(fs.face_count(), 0, "font database should start empty");

    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let shaped = shaper.shape(
        &mut fs,
        &verbatim("Hello World"),
        TextAttributes::default(),
        500.0,
    );

    // No panic, and empty output rather than partial/garbage shaping.
    assert!(shaped.lines.is_empty());
    assert_eq!(shaped.width, 0.0);
    assert_eq!(shaped.height, 0.0);
}

#[cfg(not(feature = "embedded-font"))]
#[test]
fn shaper_created_without_faces_activates_after_font_registration() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    shaper.set_metrics(&mut fs, 18.0, 22.0);
    assert!(
        fs.register_font_data(include_bytes!("../../../fonts/JetBrainsMono-Regular.ttf").to_vec())
    );

    let shaped = shaper.shape(
        &mut fs,
        &verbatim("ready"),
        TextAttributes::default(),
        500.0,
    );
    assert!(!shaped.lines.is_empty());
    assert!(shaped.height > 0.0);
}

#[cfg(feature = "embedded-font")]
#[test]
fn clusters_report_source_offsets_across_collapsed_white_space() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let prepared = prepare_inline_fragments(
        &[InlineFragment::normal("a   b")],
        InlinePreparation::default(),
    );
    let spans = [ShapingSpan {
        text: &prepared[0],
        family: None,
        font_size: 16.0,
        line_height: 20.0,
        weight: 400,
        letter_spacing: 0.0,
        metadata: 0,
    }];

    let shaped = shaper.shape_rich(&mut fs, &spans, 500.0);
    let ranges: Vec<(usize, usize)> = shaped.lines[0]
        .glyphs
        .iter()
        .map(|glyph| (glyph.source_start, glyph.source_end))
        .collect();
    // Three prepared clusters, addressed by the authored bytes they stand for:
    // the collapsed space covers the whole white-space run.
    assert_eq!(ranges, [(0, 1), (1, 4), (4, 5)]);
}

#[cfg(feature = "embedded-font")]
#[test]
fn rich_clusters_address_the_source_of_their_own_span() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let prepared = prepare_inline_fragments(
        &[
            InlineFragment::normal("one "),
            InlineFragment::normal("two"),
        ],
        InlinePreparation::default(),
    );
    let spans: Vec<ShapingSpan<'_>> = prepared
        .iter()
        .enumerate()
        .map(|(index, text)| ShapingSpan {
            text,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            letter_spacing: 0.0,
            metadata: index,
        })
        .collect();

    let shaped = shaper.shape_rich(&mut fs, &spans, 500.0);
    let second: Vec<(usize, usize)> = shaped.lines[0]
        .glyphs
        .iter()
        .filter(|glyph| glyph.metadata == 1)
        .map(|glyph| (glyph.source_start, glyph.source_end))
        .collect();
    assert_eq!(second, [(0, 1), (1, 2), (2, 3)]);
}

#[cfg(feature = "embedded-font")]
#[test]
fn clusters_on_later_hard_lines_stay_in_whole_source_offsets() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let shaped = shaper.shape(
        &mut fs,
        &verbatim("ab\ncd"),
        TextAttributes::default(),
        500.0,
    );
    assert_eq!(shaped.lines.len(), 2);
    let second: Vec<(usize, usize)> = shaped.lines[1]
        .glyphs
        .iter()
        .map(|glyph| (glyph.source_start, glyph.source_end))
        .collect();
    assert_eq!(second, [(3, 4), (4, 5)]);
}

/// Shape `text` alone at `font_size` under `letter_spacing`, wrapping at
/// `max_width`.
#[cfg(feature = "embedded-font")]
fn shape_spaced(
    fs: &mut FontSystem,
    text: &str,
    font_size: f32,
    letter_spacing: f32,
    max_width: f32,
) -> ShapedText {
    let mut shaper = TextShaper::new(fs, font_size, font_size * 1.25);
    let attributes = TextAttributes {
        letter_spacing,
        ..TextAttributes::default()
    };
    shaper.shape(fs, &verbatim(text), attributes, max_width)
}

#[cfg(feature = "embedded-font")]
fn glyphs(shaped: &ShapedText) -> Vec<&ShapedGlyph> {
    shaped.lines.iter().flat_map(|line| &line.glyphs).collect()
}

#[cfg(feature = "embedded-font")]
#[test]
fn letter_spacing_lands_in_every_cluster_advance() {
    let mut fs = FontSystem::new();
    let plain = shape_spaced(&mut fs, "abcd", 16.0, 0.0, 500.0);
    let spaced = shape_spaced(&mut fs, "abcd", 16.0, 4.0, 500.0);

    let before = glyphs(&plain);
    let after = glyphs(&spaced);
    assert_eq!(before.len(), 4, "each letter is one cluster of one glyph");
    assert_eq!(
        before.len(),
        after.len(),
        "spacing must not change clusters"
    );
    for (index, (plain, spaced)) in before.iter().zip(&after).enumerate() {
        assert!(
            (spaced.advance_width - plain.advance_width - 4.0).abs() < 0.01,
            "cluster {index} must advance 4px further"
        );
        // The pen has already moved: nothing shifts a rasterized glyph later.
        assert!(
            (spaced.layout_x - plain.layout_x - 4.0 * index as f32).abs() < 0.01,
            "cluster {index} must already sit {index} gaps along"
        );
    }
    assert!(spaced.width > plain.width, "the measured width must grow");
}

/// Cosmic Text states tracking in em; this crate states every length in logical
/// pixels. The same authored tracking must therefore add the same width at any
/// font size.
#[cfg(feature = "embedded-font")]
fn added_width(fs: &mut FontSystem, font_size: f32) -> f32 {
    let plain = shape_spaced(fs, "abcd", font_size, 0.0, 5000.0);
    let spaced = shape_spaced(fs, "abcd", font_size, 4.0, 5000.0);
    spaced.width - plain.width
}

#[cfg(feature = "embedded-font")]
#[test]
fn tracking_is_a_pixel_length_not_a_fraction_of_the_font_size() {
    let mut fs = FontSystem::new();
    for font_size in [8.0, 16.0, 48.0] {
        let added = added_width(&mut fs, font_size);
        assert!(
            (added - 16.0).abs() < 0.01,
            "4px across four clusters must add 16px at {font_size}px, added {added}"
        );
    }
}

#[cfg(feature = "embedded-font")]
#[test]
fn negative_letter_spacing_tightens_the_same_clusters() {
    let mut fs = FontSystem::new();
    let plain = shape_spaced(&mut fs, "abcd", 16.0, 0.0, 500.0);
    let tight = shape_spaced(&mut fs, "abcd", 16.0, -2.0, 500.0);

    for (plain, tight) in glyphs(&plain).iter().zip(&glyphs(&tight)) {
        assert!((tight.advance_width - plain.advance_width + 2.0).abs() < 0.01);
    }
    assert!(tight.width < plain.width);
}

/// Tracking is a shaping attribute, so the line breaker sees the widened
/// advances: text that fitted on one line stops fitting.
#[cfg(feature = "embedded-font")]
#[test]
fn letter_spacing_moves_the_wrap_point() {
    let mut fs = FontSystem::new();
    let natural = shape_spaced(&mut fs, "aaaa aaaa", 16.0, 0.0, f32::INFINITY).width;

    let plain = shape_spaced(&mut fs, "aaaa aaaa", 16.0, 0.0, natural);
    assert_eq!(plain.lines.len(), 1, "the text fits its own width unspaced");

    let spaced = shape_spaced(&mut fs, "aaaa aaaa", 16.0, 4.0, natural);
    assert!(
        spaced.lines.len() > 1,
        "spacing widens the clusters past the same width"
    );
}

/// A rich run mixes spacings, so tracking must follow the span that declared
/// it rather than the buffer.
#[cfg(feature = "embedded-font")]
#[test]
fn a_rich_span_spaces_only_its_own_text() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let plain_text = verbatim("mm");
    let spaced_text = verbatim("mm");
    let spans = [
        ShapingSpan {
            text: &plain_text,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            letter_spacing: 0.0,
            metadata: 0,
        },
        ShapingSpan {
            text: &spaced_text,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            letter_spacing: 6.0,
            metadata: 1,
        },
    ];

    let shaped = shaper.shape_rich(&mut fs, &spans, 500.0);
    let advances = |metadata: usize| -> Vec<f32> {
        glyphs(&shaped)
            .iter()
            .filter(|glyph| glyph.metadata == metadata)
            .map(|glyph| glyph.advance_width)
            .collect()
    };
    let plain = advances(0);
    let spaced = advances(1);
    assert_eq!(plain.len(), 2);
    assert_eq!(spaced.len(), 2);
    for (plain, spaced) in plain.iter().zip(&spaced) {
        assert!((spaced - plain - 6.0).abs() < 0.01);
    }
}
