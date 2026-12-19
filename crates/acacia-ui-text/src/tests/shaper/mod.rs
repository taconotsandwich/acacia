use super::*;
use crate::font_system::FontSystem;
#[cfg(feature = "embedded-font")]
use crate::preparation::{InlineFragment, InlinePreparation, prepare_inline_fragments};

#[cfg(feature = "embedded-font")]
mod bold;
#[cfg(feature = "embedded-font")]
mod breaking;
#[cfg(feature = "embedded-font")]
mod decoration;
#[cfg(feature = "embedded-font")]
mod direction;
#[cfg(feature = "embedded-font")]
mod ellipsis;
#[cfg(feature = "embedded-font")]
mod font_style;
#[cfg(feature = "embedded-font")]
mod levels;
#[cfg(feature = "embedded-font")]
mod ranges;
#[cfg(feature = "embedded-font")]
mod spacing;
#[cfg(feature = "embedded-font")]
mod text_css;

fn verbatim(text: &str) -> PreparedText {
    PreparedText::verbatim(text)
}

#[cfg(feature = "embedded-font")]
#[test]
fn shape_hello_world() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let shaped = shaper.shape(&mut fs, &verbatim("Hello World"), TextAttributes::default(), 500.0);

    assert!(!shaped.lines.is_empty(), "should produce at least one line");

    let total_glyphs: usize = shaped.lines.iter().map(|l| l.glyphs.len()).sum();
    assert!(total_glyphs > 0, "should produce glyphs");
    assert!(shaped.width > 0.0, "shaped text should have positive width");
    assert!(shaped.height > 0.0, "shaped text should have positive height");
}

#[cfg(feature = "embedded-font")]
#[test]
fn reshaping_different_text_produces_different_result() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let shaped_a = shaper.shape(&mut fs, &verbatim("Hello"), TextAttributes::default(), 500.0);
    let shaped_b = shaper.shape(&mut fs, &verbatim("World!"), TextAttributes::default(), 500.0);

    let glyphs_a: usize = shaped_a.lines.iter().map(|l| l.glyphs.len()).sum();
    let glyphs_b: usize = shaped_b.lines.iter().map(|l| l.glyphs.len()).sum();

    // "Hello" and "World!" have different character counts, so glyph counts
    // or widths should differ.
    let differs = glyphs_a != glyphs_b || (shaped_a.width - shaped_b.width).abs() > 0.01;
    assert!(differs, "different text should produce different shaped output");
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

    let rtl = shaper.shape(
        &mut fs,
        &verbatim("אב"),
        TextAttributes {
            unicode_bidi: UnicodeBidi::Plaintext,
            ..TextAttributes::default()
        },
        500.0,
    );
    assert!(rtl.lines[0].rtl);
    assert_eq!(rtl.lines[0].source_line, 0);
    assert!(rtl.lines[0].glyphs.iter().all(ShapedGlyph::is_rtl));
    assert!(
        rtl.lines[0]
            .glyphs
            .iter()
            .all(|glyph| glyph.source_start < glyph.source_end)
    );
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
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata: 7,
        },
        ShapingSpan {
            text: &right,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 700,
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata: 9,
        },
    ];

    let shaped = shaper.shape_rich(
        &mut fs,
        &spans,
        BreakPolicy::default(),
        Direction::Ltr,
        LineOverflow::Clip,
        500.0,
    );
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
    fs.set_pending_fonts(true);
    let pending = shaper.shape(&mut fs, &verbatim(text), TextAttributes::default(), 500.0);
    assert!(!pending.lines.is_empty(), "pending fonts must not block shaping");
    assert_eq!(fs.reported_missing_glyph_count(), 0);
    assert!(fs.set_pending_fonts(false));
    let first = shaper.shape(&mut fs, &verbatim(text), TextAttributes::default(), 500.0);
    assert!(
        first
            .lines
            .iter()
            .flat_map(|line| &line.glyphs)
            .any(|glyph| glyph.glyph_id == 0)
    );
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
    let shaped = shaper.shape(&mut fs, &verbatim("Hello World"), TextAttributes::default(), 500.0);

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
    assert!(fs.register_font_data(include_bytes!("../../../fonts/JetBrainsMono-Regular.ttf").to_vec()));

    let shaped = shaper.shape(&mut fs, &verbatim("ready"), TextAttributes::default(), 500.0);
    assert!(!shaped.lines.is_empty());
    assert!(shaped.height > 0.0);
}

/// A face can leave a font system as well as join it. Once the last one has
/// gone there is nothing to shape in, so plain and rich text alike shape to
/// nothing, whatever faces the system started with.
#[test]
fn shaping_after_every_face_has_left_degrades_gracefully() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let faces: Vec<_> = fs.inner().db().faces().map(|face| face.id).collect();
    for face in faces {
        fs.inner_mut().db_mut().remove_face(face);
    }
    assert_eq!(fs.face_count(), 0);

    let text = verbatim("Hello World");
    let plain = shaper.shape(&mut fs, &text, TextAttributes::default(), 500.0);
    let rich = shaper.shape_rich(
        &mut fs,
        &[ShapingSpan {
            text: &text,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata: 0,
        }],
        BreakPolicy::default(),
        Direction::Ltr,
        LineOverflow::Clip,
        500.0,
    );
    for shaped in [plain, rich] {
        assert!(shaped.lines.is_empty());
        assert_eq!((shaped.width, shaped.height), (0.0, 0.0));
    }
}

/// A rich text of no spans has no paragraph to lay out, unlike an empty
/// string, which is one empty line: it shapes to no line at all.
#[cfg(feature = "embedded-font")]
#[test]
fn a_rich_text_of_no_spans_shapes_no_line() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let shaped = shaper.shape_rich(
        &mut fs,
        &[],
        BreakPolicy::default(),
        Direction::Ltr,
        LineOverflow::Clip,
        500.0,
    );
    assert!(shaped.lines.is_empty());
    assert_eq!((shaped.width, shaped.height), (0.0, 0.0));
}

#[cfg(feature = "embedded-font")]
#[test]
fn clusters_report_source_offsets_across_collapsed_white_space() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let prepared = prepare_inline_fragments(&[InlineFragment::normal("a   b")], InlinePreparation::default());
    let spans = [ShapingSpan {
        text: &prepared[0],
        family: None,
        font_size: 16.0,
        line_height: 20.0,
        weight: 400,
        style: FontStyle::Normal,
        letter_spacing: 0.0,
        word_spacing: 0.0,
        metadata: 0,
    }];

    let shaped = shaper.shape_rich(
        &mut fs,
        &spans,
        BreakPolicy::default(),
        Direction::Ltr,
        LineOverflow::Clip,
        500.0,
    );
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
        &[InlineFragment::normal("one "), InlineFragment::normal("two")],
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
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata: index,
        })
        .collect();

    let shaped = shaper.shape_rich(
        &mut fs,
        &spans,
        BreakPolicy::default(),
        Direction::Ltr,
        LineOverflow::Clip,
        500.0,
    );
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

    let shaped = shaper.shape(&mut fs, &verbatim("ab\ncd"), TextAttributes::default(), 500.0);
    assert_eq!(shaped.lines.len(), 2);
    let second: Vec<(usize, usize)> = shaped.lines[1]
        .glyphs
        .iter()
        .map(|glyph| (glyph.source_start, glyph.source_end))
        .collect();
    assert_eq!(second, [(3, 4), (4, 5)]);
}

#[cfg(feature = "embedded-font")]
#[test]
fn line_baselines_sit_inside_their_line_boxes() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let shaped = shaper.shape(&mut fs, &verbatim("ab\ncd"), TextAttributes::default(), 500.0);
    assert_eq!(shaped.lines.len(), 2);
    for line in &shaped.lines {
        assert!(
            line.y > line.top && line.y < line.top + line.line_height,
            "baseline {} must fall inside [{}..{}]",
            line.y,
            line.top,
            line.top + line.line_height
        );
        for glyph in &line.glyphs {
            assert!(
                glyph.y > line.top && glyph.y < line.top + line.line_height,
                "glyph baseline {} must fall inside [{}..{}]",
                glyph.y,
                line.top,
                line.top + line.line_height
            );
        }
    }
}

/// A line reports how far its text reaches above and below its baseline:
/// JetBrains Mono's ascent of 1020 and descent of 300 units in its 1000-unit
/// em, at the 16px the text is set in, whatever the line height around them.
#[cfg(feature = "embedded-font")]
#[test]
fn a_line_reports_the_ascent_and_descent_of_its_font() {
    let mut fs = FontSystem::new();
    for line_height in [20.0, 40.0] {
        let mut shaper = TextShaper::new(&mut fs, 16.0, line_height);
        let shaped = shaper.shape(&mut fs, &verbatim("ab"), TextAttributes::default(), 500.0);
        let line = &shaped.lines[0];
        assert_eq!([line.ascent, line.descent], [16.32, 4.8], "in a {line_height}px line");
    }
}

#[cfg(feature = "embedded-font")]
#[test]
fn fallback_family_chain_keeps_the_trailing_run_after_a_switch() {
    let mut fs = FontSystem::new();
    assert!(fs.register_font_data(include_bytes!("../fixtures/font-face/NotoSerif-Regular.ttf").to_vec()));
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let attrs = TextAttributes {
        family: Some("\"Noto Serif\", \"JetBrains Mono\""),
        ..TextAttributes::default()
    };

    let shaped = shaper.shape(&mut fs, &verbatim("A0"), attrs, 500.0);
    let glyphs = &shaped.lines[0].glyphs;
    assert_eq!(glyphs.len(), 2, "both the primary run and the fallback tail must shape");
    assert_eq!((glyphs[0].source_start, glyphs[0].source_end), (0, 1));
    assert_eq!((glyphs[1].source_start, glyphs[1].source_end), (1, 2));
    assert_ne!(
        glyphs[0].font_id, glyphs[1].font_id,
        "`A` shapes in Noto Serif and `0` falls back to JetBrains Mono"
    );
}

#[cfg(feature = "embedded-font")]
#[test]
fn a_zero_line_height_shapes_lines_of_zero_height() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 0.0);

    let shaped = shaper.shape(&mut fs, &verbatim("one two"), TextAttributes::default(), 500.0);

    assert_eq!(shaped.lines.len(), 1);
    assert_eq!(shaped.lines[0].line_height, 0.0);
    assert_eq!(shaped.height, 0.0);
    assert!(shaped.width > 0.0, "the glyphs keep their advances");
}

#[cfg(feature = "embedded-font")]
#[test]
fn a_zero_font_size_and_line_height_shape_to_nothing_wide_or_tall() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 0.0, 0.0);

    let shaped = shaper.shape(&mut fs, &verbatim("one two"), TextAttributes::default(), 500.0);

    assert_eq!(shaped.height, 0.0);
    assert_eq!(shaped.width, 0.0);
}

#[cfg(feature = "embedded-font")]
#[test]
fn metrics_set_to_zero_shape_lines_of_zero_height() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    shaper.set_metrics(&mut fs, 0.0, 0.0);

    let shaped = shaper.shape(&mut fs, &verbatim("one two"), TextAttributes::default(), 500.0);

    assert_eq!(shaped.height, 0.0);
    shaper.set_metrics(&mut fs, 16.0, 20.0);
    let restored = shaper.shape(&mut fs, &verbatim("one two"), TextAttributes::default(), 500.0);
    assert_eq!(restored.height, 20.0);
}
