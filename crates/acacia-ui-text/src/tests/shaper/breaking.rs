//! Where lines break: what each resolved policy does to a long unbreakable
//! token, to a run written without spaces, and to text held together by a
//! no-break space.

use acacia_ui_style::{OverflowWrap, WhiteSpace, WordBreak};

use super::*;

/// A width that fits six of the embedded monospace font's advances and not the
/// texts below, so every case here has to decide whether to break or overflow.
const NARROW: f32 = 60.0;

fn policy(overflow_wrap: OverflowWrap, word_break: WordBreak) -> BreakPolicy {
    BreakPolicy::resolve(WhiteSpace::Normal, overflow_wrap, word_break)
}

fn shape_broken(
    fs: &mut FontSystem,
    text: &str,
    breaks: BreakPolicy,
    max_width: f32,
) -> ShapedText {
    let mut shaper = TextShaper::new(fs, 16.0, 20.0);
    let attributes = TextAttributes {
        breaks,
        ..TextAttributes::default()
    };
    shaper.shape(fs, &verbatim(text), attributes, max_width)
}

/// A Latin word Unicode offers no opportunity inside. Under `overflow-wrap:
/// normal` it is one line that overflows; the other keywords cut it.
#[test]
fn a_long_unbreakable_token_overflows_until_a_policy_cuts_it() {
    let mut fs = FontSystem::new();
    let token = "supercalifragilistic";

    let intact = shape_broken(
        &mut fs,
        token,
        policy(OverflowWrap::Normal, WordBreak::Normal),
        NARROW,
    );
    assert_eq!(intact.lines.len(), 1, "nothing may break inside the word");
    assert!(
        intact.width > NARROW,
        "the word overflows rather than being cut: {}",
        intact.width
    );

    for breaks in [
        policy(OverflowWrap::BreakWord, WordBreak::Normal),
        policy(OverflowWrap::Anywhere, WordBreak::Normal),
        policy(OverflowWrap::Normal, WordBreak::BreakAll),
    ] {
        let cut = shape_broken(&mut fs, token, breaks, NARROW);
        assert!(cut.lines.len() > 1, "{breaks:?} did not cut the word");
        assert!(
            cut.width <= NARROW + 0.01,
            "{breaks:?} left a line wider than the box: {}",
            cut.width
        );
        // The word is cut, not dropped: every character still shapes.
        let glyphs: usize = cut.lines.iter().map(|line| line.glyphs.len()).sum();
        assert_eq!(glyphs, token.chars().count());
    }
}

/// `word-break: break-all` breaks between clusters whether or not the word
/// would have fitted, which is what separates it from `overflow-wrap`: the
/// latter cuts a word only when the word cannot fit a line of its own.
#[test]
fn break_all_fills_a_line_that_overflow_wrap_would_have_ended() {
    let mut fs = FontSystem::new();
    // The second word fits a line of its own, so `break-word` has no emergency
    // to declare and moves the whole word down.
    let text = "ab cdefg";

    let mut first_line_end = |breaks| {
        shape_broken(&mut fs, text, breaks, NARROW).lines[0]
            .glyphs
            .last()
            .expect("the first line carries text")
            .source_end
    };

    let emergency = first_line_end(policy(OverflowWrap::BreakWord, WordBreak::Normal));
    let every = first_line_end(policy(OverflowWrap::Normal, WordBreak::BreakAll));
    assert!(
        every > emergency,
        "break-all should carry more of the second word onto the first line: \
         {every} vs {emergency}"
    );
    // The first line ends inside the second word rather than before it.
    assert!(every > "ab ".len());
}

/// A run written without spaces breaks between its characters by default. This
/// is exactly what `word-break: keep-all` exists to stop.
#[test]
fn a_cjk_run_breaks_between_characters_until_keep_all_stops_it() {
    let mut fs = FontSystem::new();
    let run = "日本語のテキスト";

    let broken = shape_broken(
        &mut fs,
        run,
        policy(OverflowWrap::Normal, WordBreak::Normal),
        NARROW,
    );
    assert!(
        broken.lines.len() > 1,
        "Unicode offers an opportunity between each pair"
    );

    let kept = shape_broken(
        &mut fs,
        run,
        policy(OverflowWrap::Normal, WordBreak::KeepAll),
        NARROW,
    );
    assert_eq!(kept.lines.len(), 1, "keep-all suppressed every opportunity");
    assert!(kept.width > NARROW, "so the run overflows: {}", kept.width);

    // `overflow-wrap` still gets its say: a run that cannot fit at all is cut
    // even under `keep-all`.
    let cut = shape_broken(
        &mut fs,
        run,
        policy(OverflowWrap::BreakWord, WordBreak::KeepAll),
        NARROW,
    );
    assert!(cut.lines.len() > 1, "the emergency break still applies");
}

/// A space the author wrote inside an otherwise unbroken run survives
/// `keep-all`, which suppresses only the implicit opportunities.
#[test]
fn keep_all_leaves_an_authored_break_alone() {
    let mut fs = FontSystem::new();
    let shaped = shape_broken(
        &mut fs,
        "日本語の テキスト",
        policy(OverflowWrap::Normal, WordBreak::KeepAll),
        NARROW,
    );
    assert_eq!(shaped.lines.len(), 2);
}

/// The joiners `keep-all` inserts are this crate's own, so no consumer sees
/// them: the glyphs stay one per authored character, the source offsets stay
/// contiguous, and the measured width is the width of the same text unjoined.
#[test]
fn keep_all_reports_only_the_characters_the_author_wrote() {
    let mut fs = FontSystem::new();
    let run = "日本語";
    let plain = shape_broken(
        &mut fs,
        run,
        policy(OverflowWrap::Normal, WordBreak::Normal),
        500.0,
    );
    let kept = shape_broken(
        &mut fs,
        run,
        policy(OverflowWrap::Normal, WordBreak::KeepAll),
        500.0,
    );

    let spans = |shaped: &ShapedText| -> Vec<(usize, usize)> {
        shaped
            .lines
            .iter()
            .flat_map(|line| &line.glyphs)
            .map(|glyph| (glyph.source_start, glyph.source_end))
            .collect()
    };
    assert_eq!(spans(&kept), [(0, 3), (3, 6), (6, 9)]);
    assert_eq!(spans(&kept), spans(&plain));
    assert!((kept.width - plain.width).abs() < 0.01);
}

/// A no-break space joins the text on either side of it: it is not a line break
/// opportunity, so the text overflows where an ordinary space would have
/// wrapped.
#[test]
fn a_no_break_space_holds_a_line_together() {
    let mut fs = FontSystem::new();
    let breaks = policy(OverflowWrap::Normal, WordBreak::Normal);

    let joined = shape_broken(&mut fs, "alpha\u{00a0}bravo", breaks, NARROW);
    assert_eq!(joined.lines.len(), 1, "a no-break space offers no break");
    assert!(joined.width > NARROW);

    let separated = shape_broken(&mut fs, "alpha bravo", breaks, NARROW);
    assert_eq!(separated.lines.len(), 2, "an ordinary space does");
}

/// A policy that never breaks lays the text out on one line however narrow the
/// box is, which is the non-wrapping `white-space` modes' whole behaviour.
#[test]
fn a_policy_that_never_breaks_ignores_the_width() {
    let mut fs = FontSystem::new();
    let shaped = shape_broken(
        &mut fs,
        "alpha bravo charlie",
        BreakPolicy::resolve(
            WhiteSpace::Nowrap,
            OverflowWrap::Anywhere,
            WordBreak::BreakAll,
        ),
        NARROW,
    );
    assert_eq!(shaped.lines.len(), 1);
    assert!(shaped.width > NARROW);
}
