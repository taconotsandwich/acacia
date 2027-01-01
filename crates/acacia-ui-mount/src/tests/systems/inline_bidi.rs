//! Bidirectional text across the places a line is cut into separately
//! shaped pieces: the edge of an inline box with margin, border or padding,
//! a change of font size, and an atomic inline. The levels are those of the
//! whole paragraph (UAX #9) and each line is ordered by them (L1, L2), with
//! each inline box's edges on the sides CSS Writing Modes 3 §2.4.3 gives
//! them. The test font draws no Hebrew; its letters still read right to
//! left, at the font's one advance.

use acacia_ecs::World;
use acacia_text::ShapedGlyph;

use super::*;

const STYLE: &str = "<style>
    html, body { margin: 0; }
    #line { width: 300px; font-size: 16px; line-height: 20px; }
    #line.rtl { direction: rtl; }
    #line.narrow { width: 85px; }
    #line.medium { width: 95px; }
    #line.pre { white-space: pre; }
    #line.auto { unicode-bidi: plaintext; }
    .pad { padding-left: 2px; }
    .big { font-size: 20px; }
    .iso { direction: ltr; unicode-bidi: isolate; }
    .override { direction: rtl; unicode-bidi: bidi-override; }
    .forced { unicode-bidi: bidi-override; }
    .edges { padding-left: 4px; padding-right: 8px; }
    i { display: inline-block; width: 10px; height: 10px; }
</style>";

fn mount(classes: &str, markup: &str) -> (World, acacia_core::Entity) {
    input_canvas(
        &format!("{STYLE}<div id=\"line\" class=\"{classes}\">{markup}</div>"),
        320,
        200,
    )
}

/// What a line holds, in canvas space: the text a glyph draws, or `#` for
/// an `<i>` box, with its left and right ends and the top of its line.
struct Piece {
    text: String,
    left: f32,
    right: f32,
    top: f32,
}

fn pieces(world: &World, entity: acacia_core::Entity) -> Vec<Piece> {
    let state = canvas(world, entity);
    let views = UIWorldViews::new(world);
    let view = views.tree(&state);
    let mut pieces = Vec::new();
    let mut pending = vec![node_index(world, entity, "#line")];
    while let Some(node) = pending.pop() {
        let rect = || state.layout_rect(world, node).expect("what the line holds is laid out");
        if view.tag(node) == "i" {
            let rect = rect();
            pieces.push(Piece {
                text: "#".to_owned(),
                left: rect.x(),
                right: rect.x() + rect.width(),
                top: rect.y(),
            });
        }
        if let Some(shape) = view.shaped_text(node) {
            let text = state.text_at(world, node).expect("a shaped node holds text");
            let rect = rect();
            for line in &shape.lines {
                pieces.extend(line.glyphs.iter().map(|glyph: &ShapedGlyph| Piece {
                    text: text[glyph.source_start..glyph.source_end].to_owned(),
                    left: rect.x() + glyph.layout_x,
                    right: rect.x() + glyph.layout_x + glyph.advance_width,
                    top: rect.y() + line.top,
                }));
            }
        }
        pending.extend(view.children(node).iter().copied().rev());
    }
    pieces
}

/// Each line of `#line`, top to bottom, as it reads left to right, without
/// the white space at its ends.
fn visual_lines(world: &World, entity: acacia_core::Entity) -> Vec<String> {
    let mut pieces = pieces(world, entity);
    // A box sits lower than the top of its line, but well within it.
    pieces.sort_by(|a, b| a.top.total_cmp(&b.top));
    let mut line = 0;
    let mut line_top = pieces.first().map_or(0.0, |piece| piece.top);
    let mut placed: Vec<(usize, Piece)> = Vec::new();
    for piece in pieces {
        if piece.top - line_top >= 10.0 {
            line += 1;
            line_top = piece.top;
        }
        placed.push((line, piece));
    }
    placed.sort_by(|(a_line, a), (b_line, b)| a_line.cmp(b_line).then(a.left.total_cmp(&b.left)));
    let mut lines: Vec<String> = Vec::new();
    for (line, piece) in placed {
        if lines.len() <= line {
            lines.push(String::new());
        }
        lines[line].push_str(&piece.text);
    }
    lines.into_iter().map(|line| line.trim().to_owned()).collect()
}

fn read(classes: &str, markup: &str) -> Vec<String> {
    let (world, entity) = mount(classes, markup);
    visual_lines(&world, entity)
}

/// Where the glyphs drawing the characters of `text` start and end on the
/// canvas.
fn extent(world: &World, entity: acacia_core::Entity, text: &str) -> (f32, f32) {
    let found: Vec<Piece> = pieces(world, entity)
        .into_iter()
        .filter(|piece| text.contains(piece.text.as_str()))
        .collect();
    assert!(!found.is_empty(), "the line draws {text}");
    let left = found.iter().map(|piece| piece.left).fold(f32::INFINITY, f32::min);
    let right = found.iter().map(|piece| piece.right).fold(f32::NEG_INFINITY, f32::max);
    (left, right)
}

fn assert_near(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= 0.01,
        "{what}: expected {expected}, got {actual}"
    );
}

/// The fragments of the element `selector` names, in canvas space, in the
/// order the element is read.
fn fragments(world: &World, entity: acacia_core::Entity, selector: &str) -> Vec<acacia_core::Rect> {
    let state = canvas(world, entity);
    let node = node_index(world, entity, selector);
    let origin = state.layout_rect(world, node).expect("the element is laid out");
    state
        .inline_layout
        .fragments(node)
        .iter()
        .map(|fragment| {
            acacia_core::engine::rect(
                origin.x() + fragment.x(),
                origin.y() + fragment.y(),
                fragment.width(),
                fragment.height(),
            )
        })
        .collect()
}

#[test]
fn right_to_left_text_reads_on_across_a_padded_edge() {
    assert_eq!(read("rtl", r#"אבג<span class="pad">דה</span>ו"#), ["והדגבא"]);
}

#[test]
fn right_to_left_text_reads_on_across_a_change_of_font_size() {
    assert_eq!(read("rtl", r#"אבג<span class="big">דה</span>ו"#), ["והדגבא"]);
}

#[test]
fn an_atomic_inline_takes_its_place_in_the_right_to_left_run() {
    assert_eq!(read("rtl", "אבג<i></i>דה"), ["הד#גבא"]);
    assert_eq!(
        read("", "אבג<i></i>דה"),
        ["הד#גבא"],
        "a neutral between two letters of one direction"
    );
}

/// Neutrals take their direction from the text on both sides of them, even
/// when that text is shaped in another piece.
#[test]
fn a_neutral_at_a_cut_resolves_against_the_text_around_it() {
    assert_eq!(read("", r#"אב<span class="pad">!</span>גד"#), ["דג!בא"]);
    assert_eq!(read("rtl", r#"אב<span class="big"> </span>cd"#), ["cd בא"]);
}

/// An isolate keeps its content's neutrals to itself; without one, the
/// sign at the end of Latin text in a right to left paragraph goes with the
/// paragraph.
#[test]
fn a_left_to_right_isolate_keeps_its_neutrals_inside() {
    assert_eq!(read("rtl", r#"א<span class="pad">ab!</span>ב"#), ["ב!abא"]);
    assert_eq!(read("rtl", r#"א<span class="pad iso">ab!</span>ב"#), ["בab!א"]);
}

#[test]
fn a_bidi_override_lays_its_content_out_in_its_own_direction() {
    assert_eq!(read("", r#"ab<span class="pad override">cde</span>f"#), ["abedcf"]);
}

/// The lines break in source order; each is then laid out right to left.
#[test]
fn reordered_text_wraps_in_source_order() {
    assert_eq!(
        read("rtl narrow", r#"אבג דהו <span class="pad">זחט ילכ</span> מנס"#),
        ["והד גבא", "כלי טחז", "סנמ"]
    );
}

/// A right to left box starts on its right: its first line takes its right
/// padding and its last line its left padding.
#[test]
fn a_right_to_left_box_takes_its_start_edge_on_the_right() {
    let (world, entity) = mount("rtl medium", r#"<span id="s" class="edges">אבג דהו זחט</span>"#);
    assert_eq!(visual_lines(&world, entity), ["והד גבא", "טחז"]);
    let [first, last] = fragments(&world, entity, "#s")[..] else {
        panic!("the box breaks over two lines");
    };
    let (first_left, first_right) = extent(&world, entity, "אבג דהו");
    let (last_left, last_right) = extent(&world, entity, "זחט");
    assert_near(first.x(), first_left, "the first line's left, which ends nothing");
    assert_near(
        first.x() + first.width(),
        first_right + 8.0,
        "the first line's right, where the box starts",
    );
    assert_near(last.x(), last_left - 4.0, "the last line's left, where the box ends");
    assert_near(
        last.x() + last.width(),
        last_right,
        "the last line's right, which starts nothing",
    );
}

/// A box that reordering splits on its line stands in two stretches, its
/// start edge on the one it starts at and its end edge on the one it ends
/// at, and each stretch leaves room for only the edges it takes.
#[test]
fn a_box_reordering_splits_takes_its_edges_on_its_outer_stretches() {
    let (world, entity) = mount("", r#"אב<span id="s" class="edges">גד ef</span>"#);
    assert_eq!(visual_lines(&world, entity), ["דגבא ef"]);
    let [start, end] = fragments(&world, entity, "#s")[..] else {
        panic!("the box stands in two stretches");
    };
    let (hebrew_left, hebrew_right) = extent(&world, entity, "גד");
    let (latin_left, latin_right) = extent(&world, entity, "ef");
    assert_near(start.x(), hebrew_left - 4.0, "the start edge");
    assert_near(
        start.x() + start.width(),
        hebrew_right,
        "the inner side of the first stretch",
    );
    assert!(end.x() >= hebrew_right, "the stretches stand apart: {start:?} {end:?}");
    assert_near(end.x() + end.width(), latin_right + 8.0, "the end edge");
    assert!(end.x() <= latin_left, "{end:?}");
    let (letters_left, _) = extent(&world, entity, "אב");
    assert_near(
        letters_left,
        hebrew_right,
        "no edge between the stretch and the text after it",
    );
}

/// The width a context is measured at is the width it lays out in: a
/// shrink-to-fit box holds its reordered line on one line.
#[test]
fn a_reordered_line_measures_as_wide_as_it_lays_out() {
    let (world, entity) = input_canvas(
        &format!(
            "{STYLE}<div id=\"fit\" style=\"display: inline-block; direction: rtl; font-size: 16px; \
             line-height: 20px\">אב<span class=\"edges\">גד ef</span> <i></i> gh</div>"
        ),
        320,
        200,
    );
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let fit = state
        .layout_rect(&world, node_index(&world, entity, "#fit"))
        .expect("the box is laid out");
    assert_near(fit.height(), 20.0, "one line");
    let pieces: Vec<Piece> = {
        let mut pieces = Vec::new();
        let mut pending = vec![node_index(&world, entity, "#fit")];
        while let Some(node) = pending.pop() {
            if let Some(shape) = view.shaped_text(node) {
                let rect = state.layout_rect(&world, node).expect("laid out");
                pieces.extend(
                    shape
                        .lines
                        .iter()
                        .flat_map(|line| line.glyphs.iter())
                        .map(|glyph| Piece {
                            text: String::new(),
                            left: rect.x() + glyph.layout_x,
                            right: rect.x() + glyph.layout_x + glyph.advance_width,
                            top: 0.0,
                        }),
                );
            }
            pending.extend(view.children(node).iter().copied().rev());
        }
        pieces
    };
    let right = pieces.iter().map(|piece| piece.right).fold(f32::NEG_INFINITY, f32::max);
    let left = pieces.iter().map(|piece| piece.left).fold(f32::INFINITY, f32::min);
    assert!(
        left >= fit.x() - 0.01 && right <= fit.x() + fit.width() + 0.01,
        "{left} {right} {fit:?}"
    );
}

/// A box that starts overriding the direction of its content lays the line
/// out again, though its text's own style is unchanged.
#[test]
fn changing_how_a_box_embeds_its_content_lays_the_line_out_again() {
    let (mut world, entity) = mount("rtl", r#"א<span id="w" class="pad">ab!</span>ב"#);
    assert_eq!(visual_lines(&world, entity), ["ב!abא"]);
    restyle_class(&mut world, entity, "w", "forced", true);
    assert_eq!(visual_lines(&world, entity), ["ב!baא"]);
}

/// Text that holds nothing right to left lays out in source order with
/// each box's edges where it opens and closes.
#[test]
fn left_to_right_text_keeps_its_source_order() {
    assert_eq!(read("", r#"ab<span class="pad">cd</span>e<i></i>f"#), ["abcde#f"]);
}

/// A forced break ends every embedding (UAX #9 X8); the boxes still open
/// across it open again on the next line.
#[test]
fn a_box_embeds_its_content_on_both_sides_of_a_forced_break() {
    assert_eq!(
        read("rtl", r#"<span class="pad iso">ab!<br>cd!</span>"#),
        ["ab!", "cd!"]
    );
}

/// Under `unicode-bidi: plaintext` each paragraph takes the direction of
/// its own first strong character.
#[test]
fn each_plaintext_paragraph_takes_its_own_direction() {
    assert_eq!(read("pre auto", "abc\nאבג!"), ["abc", "!גבא"]);
}

/// A tab ends the run on either side of it (UAX #9 L1).
#[test]
fn a_tab_stands_at_the_paragraph_level_between_runs() {
    assert_eq!(read("pre", "אב\tגד"), ["בא\tדג"]);
}

/// An inline box whose text collapsed away keeps its place, and its edges,
/// in the run around it. Its space sits between two others, so it is the
/// one that collapses whichever of a run of spaces stays.
#[test]
fn an_empty_box_keeps_its_place_in_the_run_around_it() {
    let (world, entity) = mount("", r#"אב <span class="edges"> </span> גד"#);
    assert_eq!(visual_lines(&world, entity), ["דג בא"]);
    let (_, gimel_right) = extent(&world, entity, "ג");
    let (space_left, space_right) = extent(&world, entity, " ");
    let (bet_left, _) = extent(&world, entity, "ב");
    assert_near(
        bet_left - gimel_right,
        space_right - space_left + 12.0,
        "the space and both edges of the empty box",
    );
}
