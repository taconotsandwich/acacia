use super::*;
use crate::font_system::FontSystem;

#[cfg(feature = "embedded-font")]
#[test]
fn shape_hello_world() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

    let shaped = shaper.shape(&mut fs, "Hello World", None, None, 500.0);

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

    let shaped_a = shaper.shape(&mut fs, "Hello", None, None, 500.0);
    let shaped_b = shaper.shape(&mut fs, "World!", None, None, 500.0);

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

    let accented = shaper.shape(&mut fs, "é", None, None, 500.0);
    let glyph = accented.lines[0]
        .glyphs
        .first()
        .expect("accented character should shape");
    assert_eq!((glyph.cluster_start, glyph.cluster_end), (0, "é".len()));
    assert!(!glyph.is_rtl());

    let rtl = shaper.shape(&mut fs, "אב", None, None, 500.0);
    assert!(rtl.lines[0].rtl);
    assert_eq!(rtl.lines[0].source_line, 0);
    assert!(rtl.lines[0].glyphs.iter().all(ShapedGlyph::is_rtl));
    assert!(rtl.lines[0]
        .glyphs
        .iter()
        .all(|glyph| glyph.cluster_start < glyph.cluster_end));
}

#[cfg(feature = "embedded-font")]
#[test]
fn rich_shaping_preserves_span_metadata() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let spans = [
        ShapingSpan {
            text: "left",
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            metadata: 7,
        },
        ShapingSpan {
            text: "right",
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 700,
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

#[cfg(not(feature = "embedded-font"))]
#[test]
fn shaping_without_faces_degrades_gracefully() {
    let mut fs = FontSystem::new();
    assert_eq!(fs.face_count(), 0, "font database should start empty");

    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let shaped = shaper.shape(&mut fs, "Hello World", None, None, 500.0);

    // No panic, and empty output rather than partial/garbage shaping.
    assert!(shaped.lines.is_empty());
    assert_eq!(shaped.width, 0.0);
    assert_eq!(shaped.height, 0.0);
}
