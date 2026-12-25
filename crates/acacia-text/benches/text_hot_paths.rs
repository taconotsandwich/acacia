//! Instruction counts for shaping text and for placing its glyphs in the
//! atlas, the way a mounted UI and world text do both: prepare the authored
//! text, shape it at a width, put its glyphs in the atlas, then read back
//! where each glyph landed.
//!
//! The crate keeps no shaped text, so a text shapes in full each time a caller
//! asks. The atlas is what it caches: `text.place` compares a text whose
//! glyphs are all in the atlas with one whose glyphs are all new.
//!
//! Every case uses the embedded face. It covers Latin, Greek and Cyrillic and
//! has programming ligatures, but no script that reorders or joins letters.

use std::hint::black_box;
use std::time::Duration;

use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_text::{
    BreakPolicy, FontSystem, GlyphAtlas, GlyphRasterMode, InlineFragment, InlinePreparation, OverflowWrap, ShapedText,
    TextAttributes, TextShaper, WhiteSpace, WordBreak, populate_glyph_atlas, prepare_inline_fragments,
    refresh_glyph_uvs,
};
use criterion::measurement::Measurement;
use criterion::{Bencher, Criterion, criterion_main};

const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 20.0;
/// Physical pixels per logical pixel, as on a high-density window.
const SCALE: f32 = 2.0;
const PARAGRAPH_WIDTH: f32 = 480.0;
const LOG_WIDTH: f32 = 960.0;

const LABEL: &str = "Inventory (12/40)";
const SENTENCES: [&str; 4] = [
    "The caravan leaves the northern gate at dawn, before the market opens and the road fills with carts.",
    "Bring water for three days, a lamp, and enough rope to cross the ravine if the bridge is still down!",
    "Nobody has mapped the far side: the last survey ended at the river, in 1847, with half its crew.",
    "Whoever finds the marker first keeps the claim; everyone else is paid by the day, plus a share.",
];

fn paragraph() -> String {
    SENTENCES.iter().cycle().take(6).copied().collect::<Vec<_>>().join(" ")
}

/// Log lines of about 90 characters, each with its own numbers.
fn log(lines: usize) -> String {
    (0..lines)
        .map(|line| {
            format!(
                "{:02}:{:02}:{:02} INFO  streaming: region {:04} loaded in {}.{} ms, {} entities, {} textures pending",
                line / 3600 % 24,
                line / 60 % 60,
                line % 60,
                line * 37 % 9973,
                line % 17,
                line % 10,
                line * 13 % 4096,
                line % 29,
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Source text the face draws with substituted glyphs: each operator is one
/// ligature over two or three characters.
fn operators() -> String {
    ["if a != b && c >= d => x -> y", "|> z === w <= v || u :: t"]
        .iter()
        .cycle()
        .take(20)
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

fn shape(fonts: &mut FontSystem, text: &str, white_space: WhiteSpace, width: f32) -> ShapedText {
    let mut shaper = TextShaper::new(fonts, FONT_SIZE, LINE_HEIGHT);
    let fragment = InlineFragment {
        white_space,
        ..InlineFragment::normal(text)
    };
    let prepared = prepare_inline_fragments(&[fragment], InlinePreparation::default())
        .pop()
        .expect("one fragment prepares one text");
    let attributes = TextAttributes {
        weight: Some(400),
        breaks: BreakPolicy::resolve(white_space, OverflowWrap::Normal, WordBreak::Normal),
        ..TextAttributes::default()
    };
    shaper.shape(fonts, &prepared, attributes, width)
}

/// Fonts that have shaped and drawn once, so a case counts its own text and
/// not the first read of the font file.
fn warm_fonts() -> FontSystem {
    let mut fonts = FontSystem::new();
    let shaped = shape(&mut fonts, "warm", WhiteSpace::Normal, f32::INFINITY);
    populate_glyph_atlas(&shaped, &mut fonts, &mut GlyphAtlas::new(), SCALE);
    fonts
}

fn glyph_count(shaped: &ShapedText) -> usize {
    shaped.lines.iter().map(|line| line.glyphs.len()).sum()
}

fn counted<T>(work: impl FnOnce() -> T) -> T {
    Instructions.start();
    let result = work();
    Instructions.end(());
    black_box(result)
}

/// Shapes `text` and gives the result to `check`.
fn bench_shape(
    b: &mut Bencher<'_, Instructions>,
    text: &str,
    white_space: WhiteSpace,
    width: f32,
    check: impl Fn(&mut FontSystem, &ShapedText),
) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let mut fonts = warm_fonts();
            let shaped = counted(|| shape(&mut fonts, black_box(text), white_space, width));
            check(&mut fonts, &shaped);
        }
        Duration::ZERO
    });
}

fn shape_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("text/shape");
    criterion_case!(group, "text.shape.label.chars-17", |b| {
        bench_shape(b, LABEL, WhiteSpace::Normal, f32::INFINITY, |_, shaped| {
            assert_eq!(shaped.lines.len(), 1);
            assert_eq!(glyph_count(shaped), LABEL.len());
        });
    });
    let text = paragraph();
    criterion_case!(group, "text.shape.paragraph.chars-600", |b| {
        bench_shape(b, &text, WhiteSpace::Normal, PARAGRAPH_WIDTH, |_, shaped| {
            assert!(shaped.lines.len() > 8, "the paragraph wraps");
            assert!(shaped.width <= PARAGRAPH_WIDTH);
        });
    });
    let text = operators();
    criterion_case!(group, "text.shape.ligatures.chars-550", |b| {
        bench_shape(b, &text, WhiteSpace::Normal, PARAGRAPH_WIDTH, |fonts, shaped| {
            let alone = shape(fonts, "!", WhiteSpace::Normal, f32::INFINITY);
            let operator = shaped.lines[0].glyphs[5];
            assert_eq!(&text[operator.source_start..operator.source_start + 2], "!=");
            assert_ne!(operator.glyph_id, alone.lines[0].glyphs[0].glyph_id);
        });
    });
    criterion_parameterized_cases!(
        group,
        [("text.shape.log.lines-100", 100), ("text.shape.log.lines-1000", 1000)],
        |b, &lines: &usize| {
            let text = log(lines);
            bench_shape(b, &text, WhiteSpace::PreWrap, LOG_WIDTH, |_, shaped| {
                assert_eq!(shaped.lines.last().map(|line| line.source_line), Some(lines - 1));
            });
        },
    );
    group.finish();
}

/// Puts the glyphs of `shaped` in the atlas and reads back where they landed.
fn place(shaped: &mut ShapedText, fonts: &mut FontSystem, atlas: &mut GlyphAtlas) {
    populate_glyph_atlas(shaped, fonts, atlas, SCALE);
    refresh_glyph_uvs(shaped, atlas, SCALE);
}

fn assert_placed(shaped: &ShapedText) {
    let drawn = shaped.lines.iter().flat_map(|line| &line.glyphs);
    assert!(drawn.filter(|glyph| glyph.width > 0.0).count() > glyph_count(shaped) / 2);
}

fn place_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("text/place");
    criterion_parameterized_cases!(
        group,
        [
            ("text.place.paragraph.cached", true),
            ("text.place.paragraph.new", false)
        ],
        |b, &cached: &bool| {
            b.iter_custom(|iterations| {
                for _ in 0..iterations {
                    let mut fonts = warm_fonts();
                    let mut atlas = GlyphAtlas::new();
                    let mut shaped = shape(&mut fonts, &paragraph(), WhiteSpace::Normal, PARAGRAPH_WIDTH);
                    if cached {
                        place(&mut shaped, &mut fonts, &mut atlas);
                    }
                    let revision = atlas.data_revision();
                    counted(|| place(&mut shaped, &mut fonts, &mut atlas));
                    assert_eq!(atlas.data_revision() == revision, cached);
                    assert_placed(&shaped);
                }
                Duration::ZERO
            });
        },
    );
    group.finish();
}

/// Every printable ASCII character but the space, drawn in `mode`.
fn printable(fonts: &mut FontSystem, font_size: f32, mode: GlyphRasterMode) -> ShapedText {
    let text: String = ('!'..='~').flat_map(|character| [character, ' ']).collect();
    let mut shaped = shape(fonts, &text, WhiteSpace::Normal, f32::INFINITY);
    shaped.raster_mode = mode;
    for glyph in shaped.lines.iter_mut().flat_map(|line| &mut line.glyphs) {
        glyph.font_size = font_size;
    }
    shaped
}

/// A new atlas holding the printable characters at each of the `sizes` first
/// font sizes from 24 pixels up.
fn filled_atlas(fonts: &mut FontSystem, sizes: usize) -> GlyphAtlas {
    let mut atlas = GlyphAtlas::new();
    for size in 0..sizes {
        let shaped = printable(fonts, 24.0 + size as f32, GlyphRasterMode::Smooth);
        populate_glyph_atlas(&shaped, fonts, &mut atlas, SCALE);
    }
    atlas
}

fn atlas_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("text/atlas");
    criterion_parameterized_cases!(
        group,
        [
            ("text.atlas.insert.smooth-94", GlyphRasterMode::Smooth),
            ("text.atlas.insert.sdf-94", GlyphRasterMode::Sdf),
        ],
        |b, &mode: &GlyphRasterMode| {
            b.iter_custom(|iterations| {
                for _ in 0..iterations {
                    let mut fonts = warm_fonts();
                    let mut atlas = GlyphAtlas::new();
                    let shaped = printable(&mut fonts, FONT_SIZE, mode);
                    counted(|| populate_glyph_atlas(&shaped, &mut fonts, &mut atlas, SCALE));
                    assert_eq!(atlas.glyph_count(), 95, "the characters and the space between them");
                }
                Duration::ZERO
            });
        },
    );
    criterion_case!(group, "text.atlas.grow.1024-to-2048", |b| {
        b.iter_custom(|iterations| {
            for _ in 0..iterations {
                let mut fonts = warm_fonts();
                let sizes = (1..)
                    .find(|&sizes| filled_atlas(&mut fonts, sizes).width() > 1024)
                    .expect("the atlas grows");
                let mut atlas = filled_atlas(&mut fonts, sizes - 1);
                assert_eq!(atlas.width(), 1024);
                let shaped = printable(&mut fonts, 23.0 + sizes as f32, GlyphRasterMode::Smooth);
                counted(|| populate_glyph_atlas(&shaped, &mut fonts, &mut atlas, SCALE));
                assert_eq!(atlas.width(), 2048);
            }
            Duration::ZERO
        });
    });
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, shape_cases, place_cases, atlas_cases);
criterion_main!(benches);
