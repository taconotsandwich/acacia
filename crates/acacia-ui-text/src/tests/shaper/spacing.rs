//! Letter spacing and word spacing: where the extra width lands, and what
//! it does to the lines that carry it.

use super::*;

/// Shape `text` alone at `font_size` under `letter_spacing`, wrapping at
/// `max_width`.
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

fn glyphs(shaped: &ShapedText) -> Vec<&ShapedGlyph> {
    shaped.lines.iter().flat_map(|line| &line.glyphs).collect()
}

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
fn added_width(fs: &mut FontSystem, font_size: f32) -> f32 {
    let plain = shape_spaced(fs, "abcd", font_size, 0.0, 5000.0);
    let spaced = shape_spaced(fs, "abcd", font_size, 4.0, 5000.0);
    spaced.width - plain.width
}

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
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata: 0,
        },
        ShapingSpan {
            text: &spaced_text,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            style: FontStyle::Normal,
            letter_spacing: 6.0,
            word_spacing: 0.0,
            metadata: 1,
        },
    ];

    let shaped = shaper.shape_rich(
        &mut fs,
        &spans,
        BreakPolicy::default(),
        Direction::Auto,
        LineOverflow::Clip,
        500.0,
    );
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

fn shape_worded(fs: &mut FontSystem, text: &str, word_spacing: f32, max_width: f32) -> ShapedText {
    let mut shaper = TextShaper::new(fs, 16.0, 20.0);
    let attributes = TextAttributes {
        word_spacing,
        ..TextAttributes::default()
    };
    shaper.shape(fs, &verbatim(text), attributes, max_width)
}

/// Word spacing widens the separators and nothing else, so every non-space
/// advance is untouched and each space grows by exactly the authored amount.
#[test]
fn word_spacing_widens_only_the_separators() {
    let mut fs = FontSystem::new();
    let plain = shape_worded(&mut fs, "ab cd ef", 0.0, 500.0);
    let spaced = shape_worded(&mut fs, "ab cd ef", 5.0, 500.0);

    let plain = glyphs(&plain);
    let spaced = glyphs(&spaced);
    assert_eq!(plain.len(), spaced.len());
    let text = "ab cd ef";
    let mut widened = 0;
    for (plain, spaced) in plain.iter().zip(&spaced) {
        let separator = text[plain.source_start..plain.source_end].starts_with(' ');
        let delta = spaced.advance_width - plain.advance_width;
        if separator {
            assert!(
                (delta - 5.0).abs() < 0.01,
                "separator advance moved by {delta}"
            );
            widened += 1;
        } else {
            assert!((delta).abs() < 0.01, "letter advance moved by {delta}");
        }
    }
    assert_eq!(widened, 2);
}

/// The extra width reaches the measured line, which is what lets it move wraps.
#[test]
fn word_spacing_reaches_the_measured_width() {
    let mut fs = FontSystem::new();
    let plain = shape_worded(&mut fs, "ab cd ef", 0.0, 500.0);
    let spaced = shape_worded(&mut fs, "ab cd ef", 5.0, 500.0);
    assert!((spaced.width - plain.width - 10.0).abs() < 0.05);
}

/// Text with no separator has nothing for word spacing to land on, so it takes
/// the unsplit path and shapes byte for byte as it did before.
#[test]
fn text_without_separators_is_untouched_by_word_spacing() {
    let mut fs = FontSystem::new();
    let plain = shape_worded(&mut fs, "abcdef", 0.0, 500.0);
    let spaced = shape_worded(&mut fs, "abcdef", 12.0, 500.0);
    assert_eq!(plain.width, spaced.width);
    let plain: Vec<f32> = glyphs(&plain).iter().map(|g| g.advance_width).collect();
    let spaced: Vec<f32> = glyphs(&spaced).iter().map(|g| g.advance_width).collect();
    assert_eq!(plain, spaced);
}

/// A no-break space is a word separator even though it never collapses and
/// never offers a line break, and the other Unicode spaces are not.
#[test]
fn a_no_break_space_takes_word_spacing_and_an_en_space_does_not() {
    let mut fs = FontSystem::new();
    for (text, separators) in [("ab\u{a0}cd", 1), ("ab\u{2002}cd", 0)] {
        let plain = shape_worded(&mut fs, text, 0.0, 500.0);
        let spaced = shape_worded(&mut fs, text, 7.0, 500.0);
        let expected = 7.0 * separators as f32;
        assert!(
            (spaced.width - plain.width - expected).abs() < 0.05,
            "{text:?} grew by {}",
            spaced.width - plain.width
        );
    }
}

/// Splitting spans must not disturb the mapping back to source, since the split
/// text concatenates to the same bytes.
#[test]
fn word_spacing_keeps_source_offsets_intact() {
    let mut fs = FontSystem::new();
    let plain = shape_worded(&mut fs, "ab cd", 0.0, 500.0);
    let spaced = shape_worded(&mut fs, "ab cd", 4.0, 500.0);
    let ranges = |shaped: &ShapedText| -> Vec<(usize, usize)> {
        glyphs(shaped)
            .iter()
            .map(|glyph| (glyph.source_start, glyph.source_end))
            .collect()
    };
    assert_eq!(ranges(&plain), ranges(&spaced));
}

/// Word spacing is fed to shaping, so a line that fit without it stops fitting
/// once the separators grow.
#[test]
fn word_spacing_moves_the_wrap_point() {
    let mut fs = FontSystem::new();
    let natural = shape_worded(&mut fs, "aa bb cc", 0.0, 500.0).width;
    let plain = shape_worded(&mut fs, "aa bb cc", 0.0, natural + 1.0);
    let spaced = shape_worded(&mut fs, "aa bb cc", 20.0, natural + 1.0);
    assert_eq!(plain.lines.len(), 1);
    assert!(
        spaced.lines.len() > 1,
        "widened separators should no longer fit on one line"
    );
}

/// Letter spacing and word spacing add up on a separator: it is a cluster like
/// any other, so it takes tracking too.
#[test]
fn letter_spacing_and_word_spacing_add_on_a_separator() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let attributes = TextAttributes {
        letter_spacing: 3.0,
        word_spacing: 5.0,
        ..TextAttributes::default()
    };
    let tracked = TextAttributes {
        letter_spacing: 3.0,
        ..TextAttributes::default()
    };
    let both = shaper.shape(&mut fs, &verbatim("ab cd"), attributes, 500.0);
    let tracked = shaper.shape(&mut fs, &verbatim("ab cd"), tracked, 500.0);
    assert!((both.width - tracked.width - 5.0).abs() < 0.05);
}

/// A rich run mixes word spacings, so each span must widen only its own
/// separators.
#[test]
fn a_rich_span_words_only_its_own_text() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let plain_text = verbatim("a b");
    let spaced_text = verbatim("a b");
    let spans = [
        ShapingSpan {
            text: &plain_text,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata: 0,
        },
        ShapingSpan {
            text: &spaced_text,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 9.0,
            metadata: 1,
        },
    ];

    let shaped = shaper.shape_rich(
        &mut fs,
        &spans,
        BreakPolicy::default(),
        Direction::Auto,
        LineOverflow::Clip,
        500.0,
    );
    let advances = |metadata: usize| -> Vec<f32> {
        glyphs(&shaped)
            .iter()
            .filter(|glyph| glyph.metadata == metadata)
            .map(|glyph| glyph.advance_width)
            .collect()
    };
    let plain = advances(0);
    let spaced = advances(1);
    // Each span shapes "a b": a letter, its separator, a letter.
    assert_eq!(plain.len(), 3);
    assert_eq!(spaced.len(), 3);
    assert!((spaced[0] - plain[0]).abs() < 0.01);
    assert!((spaced[1] - plain[1] - 9.0).abs() < 0.01);
    assert!((spaced[2] - plain[2]).abs() < 0.01);
}
