use super::*;
/// A Hebrew letter: a strong right-to-left character, which is what the
/// bidirectional algorithm reads a paragraph's own direction from. The shaping
/// font need not draw it for the reading to be the same.
const ALEF: &str = "\u{05d0}";

/// Shape `text` under an authored base `direction`.
fn shape_directed(fs: &mut FontSystem, text: &str, direction: Direction, max_width: f32) -> ShapedText {
    let mut shaper = TextShaper::new(fs, 16.0, 20.0);
    let attributes = TextAttributes {
        direction,
        ..TextAttributes::default()
    };
    shaper.shape(fs, &verbatim(text), attributes, max_width)
}

/// Shape `text` under `unicode-bidi: plaintext` (what `dir="auto"` sets).
fn shape_plaintext(fs: &mut FontSystem, text: &str, max_width: f32) -> ShapedText {
    let mut shaper = TextShaper::new(fs, 16.0, 20.0);
    let attributes = TextAttributes {
        unicode_bidi: UnicodeBidi::Plaintext,
        ..TextAttributes::default()
    };
    shaper.shape(fs, &verbatim(text), attributes, max_width)
}

/// The source range of every glyph on the first line, in visual order.
fn ranges(shaped: &ShapedText) -> Vec<(usize, usize)> {
    shaped.lines[0]
        .glyphs
        .iter()
        .map(|glyph| (glyph.source_start, glyph.source_end))
        .collect()
}

/// An authored direction states what `unicode-bidi: plaintext` would otherwise
/// read from the text itself: `rtl` lays Latin text out right to left, and
/// `ltr` lays a Hebrew paragraph left to right.
#[test]
fn an_authored_direction_replaces_the_one_the_text_states() {
    let mut fs = FontSystem::new();

    assert!(!shape_plaintext(&mut fs, "abc", 500.0).lines[0].rtl);
    assert!(shape_directed(&mut fs, "abc", Direction::Rtl, 500.0).lines[0].rtl);
    assert!(!shape_directed(&mut fs, "abc", Direction::Ltr, 500.0).lines[0].rtl);

    let hebrew = format!("{ALEF}{ALEF}");
    assert!(shape_plaintext(&mut fs, &hebrew, 500.0).lines[0].rtl);
    assert!(!shape_directed(&mut fs, &hebrew, Direction::Ltr, 500.0).lines[0].rtl);
    assert!(shape_directed(&mut fs, &hebrew, Direction::Rtl, 500.0).lines[0].rtl);

    let mixed = format!("abc\n{hebrew}");
    let per_para = shape_plaintext(&mut fs, &mixed, 500.0);
    assert_eq!(per_para.lines.len(), 2);
    assert!(!per_para.lines[0].rtl);
    assert!(per_para.lines[1].rtl);
}

/// Every paragraph of a text is directed, not only the first, so a preserved
/// line ending does not hand the next line back to the text's own reading.
#[test]
fn every_line_of_a_text_takes_the_authored_direction() {
    let mut fs = FontSystem::new();
    let shaped = shape_directed(&mut fs, "abc\ndef", Direction::Rtl, 500.0);

    assert_eq!(shaped.lines.len(), 2, "two paragraphs, two lines");
    for line in &shaped.lines {
        assert!(line.rtl, "every line should read right to left");
    }
}

/// The mark that states the direction is not authored text: it draws no glyph
/// and stands for no source bytes, so a directed text reports the same clusters
/// and width as `unicode-bidi: plaintext`.
#[test]
fn the_mark_that_states_the_direction_is_not_part_of_the_text() {
    let mut fs = FontSystem::new();
    let plaintext = shape_plaintext(&mut fs, "abc def", 500.0);
    let ltr = shape_directed(&mut fs, "abc def", Direction::Ltr, 500.0);
    let rtl = shape_directed(&mut fs, "abc def", Direction::Rtl, 500.0);

    assert_eq!(ranges(&ltr), ranges(&plaintext), "left to right is what it read");
    let mut directed = ranges(&rtl);
    directed.sort();
    assert_eq!(
        directed,
        ranges(&plaintext),
        "a forced direction reorders runs, it does not change what they cover"
    );
    assert!(
        (ltr.width - plaintext.width).abs() <= 0.01,
        "the mark takes no width: {} vs {}",
        ltr.width,
        plaintext.width
    );
}

/// The mark is not spaced either: tracking lands on the characters the author
/// wrote, so a directed text measures the same as `unicode-bidi: plaintext`.
#[test]
fn the_mark_collects_no_letter_spacing() {
    let mut fs = FontSystem::new();
    let mut spaced = |direction: Direction, unicode_bidi: UnicodeBidi| {
        let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
        let attributes = TextAttributes {
            letter_spacing: 3.0,
            direction,
            unicode_bidi,
            ..TextAttributes::default()
        };
        shaper.shape(&mut fs, &verbatim("abc"), attributes, 500.0).width
    };
    let plaintext = spaced(Direction::Ltr, UnicodeBidi::Plaintext);
    let directed = spaced(Direction::Ltr, UnicodeBidi::Normal);

    assert!(
        (directed - plaintext).abs() <= 0.01,
        "a directed text should measure as the same text does: {directed} vs {plaintext}"
    );
}

/// Cosmic Text lays a right-to-left line out from the width it is given, so a
/// text that shapes unbounded is laid out from its own width instead of from
/// infinity.
#[test]
fn an_unbounded_right_to_left_text_is_laid_out_from_its_own_width() {
    let mut fs = FontSystem::new();
    let rtl = shape_directed(&mut fs, "abc", Direction::Rtl, f32::INFINITY);
    let ltr = shape_directed(&mut fs, "abc", Direction::Ltr, f32::INFINITY);

    assert!(rtl.width.is_finite() && rtl.width > 0.0, "{}", rtl.width);
    assert!(
        (rtl.width - ltr.width).abs() <= 0.01,
        "the same text measures the same either way: {} vs {}",
        rtl.width,
        ltr.width
    );
    for glyph in &rtl.lines[0].glyphs {
        assert!(
            glyph.layout_x.is_finite() && glyph.x.is_finite(),
            "an unbounded line should still place its glyphs: {glyph:?}"
        );
        assert!(
            glyph.layout_x >= -0.01 && glyph.layout_x <= rtl.width + 0.01,
            "a glyph should sit on the line it was laid out on: {glyph:?}"
        );
    }
}

/// A caret keeps the visual side of the run it marks: in a paragraph whose base
/// direction puts the Hebrew last, the caret before it is the rightmost, and
/// forcing the other direction moves the caret with the run rather than leaving
/// it behind.
#[test]
fn a_caret_keeps_its_side_of_the_run_it_marks() {
    let mut fs = FontSystem::new();
    let text = format!("{ALEF}b");
    let (hebrew_end, text_end) = (ALEF.len(), text.len());

    let ltr = shape_directed(&mut fs, &text, Direction::Ltr, 500.0);
    let ltr = &ltr.lines[0];
    // Left to right the Hebrew comes first, so the caret before it opens the
    // line and the caret after the Latin closes it. The caret between them is
    // one visual position, which is where the two runs meet.
    assert!(
        ltr.caret_offset_x(&text, 0) < ltr.caret_offset_x(&text, text_end),
        "the line should run left to right"
    );
    assert!(
        (ltr.caret_offset_x(&text, 0) - ltr.caret_offset_x(&text, hebrew_end)).abs() <= 0.01,
        "the two runs meet at one visual position"
    );

    let rtl = shape_directed(&mut fs, &text, Direction::Rtl, 500.0);
    let rtl = &rtl.lines[0];
    // Right to left the Hebrew is last in visual order, so the caret before it
    // is now the rightmost of the three and the Latin run has moved to the
    // near side of the line.
    assert!(
        rtl.caret_offset_x(&text, 0) > rtl.caret_offset_x(&text, text_end),
        "the caret before the Hebrew should be the far one"
    );
    assert!(
        rtl.caret_offset_x(&text, text_end) > rtl.caret_offset_x(&text, hebrew_end),
        "the Latin run should still read left to right inside the paragraph"
    );
}

/// A first-line indent lays the rest of its paragraph out again, apart from
/// the first line, and the authored direction holds there too: a left to right
/// paragraph whose second line opens with a right to left word still reads
/// left to right, the Hebrew first and the Latin after it.
#[test]
fn an_indented_paragraph_keeps_its_direction_past_the_first_line() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let text = format!("alpha {} xyz", ALEF.repeat(6));
    let attributes = TextAttributes {
        direction: Direction::Ltr,
        text_indent: 40.0,
        ..TextAttributes::default()
    };
    let shaped = shaper.shape(&mut fs, &verbatim(&text), attributes, 140.0);

    let [_, second] = shaped.lines.as_slice() else {
        panic!("the indent wraps the text onto two lines, got {}", shaped.lines.len());
    };
    let latin: Vec<&ShapedGlyph> = second
        .glyphs
        .iter()
        .filter(|glyph| {
            text[glyph.source_start..glyph.source_end]
                .bytes()
                .all(|byte| byte.is_ascii_alphabetic())
        })
        .collect();
    assert_eq!(latin.len(), 3, "xyz wraps onto the second line");
    assert!(
        latin.iter().all(|glyph| glyph.bidi_level == 0),
        "Latin text in a left to right paragraph lays out at the paragraph's own level"
    );
    let hebrew_end = second
        .glyphs
        .iter()
        .filter(|glyph| glyph.is_rtl())
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(f32::MIN, f32::max);
    let latin_start = latin.iter().map(|glyph| glyph.layout_x).fold(f32::MAX, f32::min);
    assert!(
        hebrew_end <= latin_start + 0.01,
        "the word written first comes first: Hebrew ends at {hebrew_end}, Latin starts at {latin_start}"
    );
}

#[test]
fn an_indented_rtl_paragraph_keeps_its_direction_past_the_first_line() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let text = format!("{} alpha {}", ALEF.repeat(6), ALEF.repeat(3));
    let attributes = TextAttributes {
        direction: Direction::Rtl,
        text_indent: 40.0,
        ..TextAttributes::default()
    };
    let shaped = shaper.shape(&mut fs, &verbatim(&text), attributes, 140.0);

    let [_, second] = shaped.lines.as_slice() else {
        panic!("the indent wraps the text onto two lines, got {}", shaped.lines.len());
    };
    let latin: Vec<&ShapedGlyph> = second
        .glyphs
        .iter()
        .filter(|glyph| {
            text[glyph.source_start..glyph.source_end]
                .bytes()
                .all(|byte| byte.is_ascii_alphabetic())
        })
        .collect();
    assert_eq!(latin.len(), 5, "alpha wraps onto the second line");
    assert!(
        latin.iter().all(|glyph| glyph.bidi_level == 2),
        "Latin text in a right to left paragraph embeds at level 2"
    );
    let hebrew_end = second
        .glyphs
        .iter()
        .filter(|glyph| glyph.is_rtl())
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(f32::MIN, f32::max);
    let latin_start = latin.iter().map(|glyph| glyph.layout_x).fold(f32::MAX, f32::min);
    assert!(
        hebrew_end <= latin_start + 0.01,
        "RTL keeps trailing Hebrew left of alpha: {hebrew_end} vs {latin_start}"
    );
}
