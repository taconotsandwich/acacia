//! Instruction counts for laying out inline formatting contexts and tables.
//!
//! Text is modelled by word widths, so the counts measure layout, not
//! shaping. A paragraph's lines are broken by `format`, which the layout
//! calls through an inline layout delegate; a text leaf (a table cell's
//! text, an inline-block's label) reports the size its words take at the
//! width it is offered.

use acacia_core::engine::EntityBits;
use std::collections::HashMap;
use std::hint::black_box;

use acacia_benchmark_support::criterion_parameterized_cases;
use acacia_ui_layout::{
    InlineContext, InlineLayoutDelegate, InlineOutput, LayoutTree, TableSpans, UINodeData, computed_to_taffy, table_box,
};
use acacia_ui_style::{
    BorderCollapse, BorderStyle, ComputedStyle, Display, LengthPercentage, LengthPercentageAuto, Sides, TableLayout,
};
use criterion::{BatchSize, Criterion, criterion_main};
use taffy::{AvailableSpace, NodeId, Size};

const LINE_HEIGHT: f32 = 18.0;
const ASCENT: f32 = 14.0;
const SPACE: f32 = 4.0;
const TEXT_LINE_HEIGHT: f32 = 16.0;
const VIEWPORT_HEIGHT: f32 = 2000.0;

/// The width of word `index` of a run of `count` words.
fn word_width(count: u32, index: u32) -> f32 {
    18.0 + ((index * 13 + count * 7) % 29) as f32
}

/// The size a text leaf of `words` words takes: broken at the width it is
/// given, or at its widest word for min-content, or on one line.
fn measure_text(words: u32, known: Size<Option<f32>>, available: Size<AvailableSpace>) -> Size<f32> {
    if words == 0 {
        return Size::ZERO;
    }
    let limit = known.width.unwrap_or(match available.width {
        AvailableSpace::Definite(width) => width,
        AvailableSpace::MinContent => 0.0,
        AvailableSpace::MaxContent => f32::INFINITY,
    });
    let (mut x, mut widest, mut lines) = (0.0_f32, 0.0_f32, 1.0_f32);
    for index in 0..words {
        let word = word_width(words, index);
        if x > 0.0 && x + SPACE + word > limit {
            lines += 1.0;
            x = word;
        } else if x > 0.0 {
            x += SPACE + word;
        } else {
            x = word;
        }
        widest = widest.max(x);
    }
    Size {
        width: known.width.unwrap_or(widest),
        height: known.height.unwrap_or(lines * TEXT_LINE_HEIGHT),
    }
}

fn block(display: Display) -> ComputedStyle {
    ComputedStyle {
        display,
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Inline formatting
// ---------------------------------------------------------------------------

/// What a paragraph's lines hold, in source order.
#[derive(Clone, Copy)]
enum Item {
    Word(f32),
    /// The start of an inline box, with its inline-start margin, border and
    /// padding.
    Open(f32),
    /// The end of an inline box, with its inline-end edges.
    Close(f32),
    /// An atomic inline: the paragraph's `n`th box.
    Atomic(usize),
    /// A text node of white space only between inline siblings: it
    /// collapses into the space between the words around it.
    Space,
}

struct Formatted {
    width: f32,
    height: f32,
    baseline: f32,
    /// Where each atomic box sits: its start and its line's top.
    atomics: Vec<[f32; 2]>,
}

/// Break `items` into lines `width` wide, with atomic boxes at `sizes`.
fn format(items: &[Item], width: f32, sizes: &[[f32; 2]]) -> Formatted {
    let (mut x, mut widest, mut line_top, mut line_height) = (0.0_f32, 0.0_f32, 0.0_f32, LINE_HEIGHT);
    let mut atomics = vec![[0.0; 2]; sizes.len()];
    for item in items {
        let (advance, height) = match *item {
            Item::Word(word) => (word, LINE_HEIGHT),
            Item::Open(edge) | Item::Close(edge) => {
                x += edge;
                continue;
            }
            Item::Space => continue,
            Item::Atomic(index) => (sizes[index][0], sizes[index][1] + LINE_HEIGHT - ASCENT),
        };
        let start = if x > 0.0 && x + SPACE + advance > width {
            line_top += line_height;
            line_height = LINE_HEIGHT;
            x = advance;
            0.0
        } else if x > 0.0 {
            x += SPACE + advance;
            x - advance
        } else {
            x = advance;
            0.0
        };
        if let Item::Atomic(index) = *item {
            atomics[index] = [start, line_top];
        }
        line_height = line_height.max(height);
        widest = widest.max(x);
    }
    Formatted {
        width: widest,
        height: line_top + line_height,
        baseline: ASCENT,
        atomics,
    }
}

struct Paragraph {
    items: Vec<Item>,
    atomics: Vec<NodeId>,
}

/// The paragraphs of a document by the node their lines are laid out in,
/// which formats them when the layout asks.
struct Paragraphs(HashMap<NodeId, Paragraph>);

impl InlineLayoutDelegate for Paragraphs {
    fn measure(
        &mut self,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
        _: NodeId,
        data: Option<&mut UINodeData>,
        _: &taffy::Style,
    ) -> Size<f32> {
        measure_text(data.map_or(0, |data| data.entity.index()), known, available)
    }

    fn layout_inline(&mut self, context: &mut InlineContext<'_, '_, '_>) -> InlineOutput {
        let Some(paragraph) = self.0.remove(&context.node()) else {
            return InlineOutput::default();
        };
        let line_width = context.width().line_width();
        let laid_out: Vec<_> = paragraph
            .atomics
            .iter()
            .map(|&atomic| context.layout_atomic(self, atomic, line_width))
            .collect();
        let sizes: Vec<_> = laid_out.iter().map(|atomic| atomic.size).collect();
        let formatted = format(&paragraph.items, line_width, &sizes);
        if context.performs_layout() {
            for ((&atomic, size), at) in paragraph.atomics.iter().zip(&sizes).zip(&formatted.atomics) {
                context.place_atomic(atomic, *at, *size);
            }
        }
        self.0.insert(context.node(), paragraph);
        InlineOutput {
            width: formatted.width,
            height: formatted.height,
            first_baseline: Some(formatted.baseline),
            last_baseline: Some(formatted.height - LINE_HEIGHT + formatted.baseline),
        }
    }
}

struct InlineDocument {
    tree: LayoutTree,
    first: NodeId,
    paragraphs: Paragraphs,
}

/// `count` paragraphs of about forty words each, with two bordered spans,
/// two images and an inline-block label between the words. White space
/// that puts nothing on a line follows each paragraph, a text node layout
/// hides, and every fourth paragraph is followed by three spans with white
/// space between them, in an anonymous inline context of their own.
fn inline_document(count: usize) -> InlineDocument {
    let mut tree = LayoutTree::new();
    let root = tree.add_anonymous_node(
        computed_to_taffy(&block(Display::Block)),
        acacia_core::Entity::new(0, 1),
    );
    tree.set_root(root);
    let mut paragraphs = HashMap::with_capacity(count);
    let mut first = None;
    for paragraph in 0..count {
        let host = tree.add_anonymous_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Block,
                margin: Sides {
                    bottom: LengthPercentageAuto::Px(8.0),
                    ..Sides::all(LengthPercentageAuto::Px(0.0))
                },
                ..Default::default()
            }),
            acacia_core::Entity::new(0, 1),
        );
        tree.add_child(root, host);
        let context = tree.add_anonymous_node(
            computed_to_taffy(&block(Display::Block)),
            acacia_core::Entity::new(0, 1),
        );
        tree.set_inline_context(context, true);
        tree.add_child(host, context);
        first.get_or_insert(context);
        let image = ComputedStyle {
            display: Display::InlineBlock,
            width: LengthPercentageAuto::Px(16.0),
            height: LengthPercentageAuto::Px(16.0),
            ..Default::default()
        };
        let label = ComputedStyle {
            display: Display::InlineBlock,
            padding: Sides::all(LengthPercentage::Px(2.0)),
            ..Default::default()
        };
        let mut atomics = Vec::new();
        for style in [&image, &label, &image] {
            let atomic = tree.add_anonymous_node(computed_to_taffy(style), acacia_core::Entity::new(0, 1));
            tree.add_child(context, atomic);
            if style.display == Display::InlineBlock && style.width == LengthPercentageAuto::Auto {
                let text = tree.add_anonymous_node(
                    computed_to_taffy(&block(Display::Block)),
                    acacia_core::Entity::new(2, 1),
                );
                tree.add_child(atomic, text);
            }
            atomics.push(atomic);
        }
        let words = 36 + (paragraph as u32 % 9);
        let mut items = Vec::new();
        for index in 0..words {
            match index {
                5 | 21 => items.push(Item::Open(3.0)),
                9 => items.push(Item::Atomic(0)),
                17 => items.push(Item::Atomic(1)),
                30 => items.push(Item::Atomic(2)),
                _ => {}
            }
            items.push(Item::Word(word_width(words, index)));
            if matches!(index, 8 | 26) {
                items.push(Item::Close(3.0));
            }
        }
        paragraphs.insert(context, Paragraph { items, atomics });
        let space = tree.add_anonymous_node(
            taffy::Style {
                display: taffy::Display::None,
                ..taffy::Style::default()
            },
            acacia_core::Entity::new(0, 1),
        );
        tree.add_child(root, space);
        if paragraph % 4 == 3 {
            let context = tree.add_anonymous_node(
                computed_to_taffy(&block(Display::Block)),
                acacia_core::Entity::new(0, 1),
            );
            tree.set_inline_context(context, true);
            tree.add_child(root, context);
            let mut items = Vec::new();
            for span in 0..3 {
                if span > 0 {
                    items.push(Item::Space);
                }
                items.push(Item::Open(0.0));
                items.push(Item::Word(word_width(3, span)));
                items.push(Item::Close(0.0));
            }
            paragraphs.insert(
                context,
                Paragraph {
                    items,
                    atomics: Vec::new(),
                },
            );
            let space = tree.add_anonymous_node(
                taffy::Style {
                    display: taffy::Display::None,
                    ..taffy::Style::default()
                },
                acacia_core::Entity::new(0, 1),
            );
            tree.add_child(root, space);
        }
    }
    InlineDocument {
        tree,
        first: first.expect("a document has a paragraph"),
        paragraphs: Paragraphs(paragraphs),
    }
}

fn measure(tree: &mut LayoutTree, width: f32) {
    tree.compute_with_measure(width, VIEWPORT_HEIGHT, |known, available, _, data, _| {
        measure_text(data.map_or(0, |data| data.entity.index()), known, available)
    });
}

fn inline_cases(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("ui-layout/inline");
    criterion_parameterized_cases!(
        group,
        [
            ("ui-layout.inline.paragraphs-8.width-240", (8, 240.0)),
            ("ui-layout.inline.paragraphs-8.width-960", (8, 960.0)),
            ("ui-layout.inline.paragraphs-64.width-240", (64, 240.0)),
            ("ui-layout.inline.paragraphs-64.width-960", (64, 960.0)),
        ],
        |b, &(count, width): &(usize, f32)| {
            b.iter_batched(
                || inline_document(count),
                |mut document| {
                    document
                        .tree
                        .compute_with_inline(width, VIEWPORT_HEIGHT, &mut document.paragraphs);
                    black_box(document.tree.layout(document.first));
                },
                BatchSize::SmallInput,
            );
        },
    );
    group.finish();
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

const COLUMNS: u32 = 6;

#[derive(Clone, Copy)]
struct TableCase {
    rows: u32,
    layout: TableLayout,
    collapse: BorderCollapse,
    spans: bool,
}

fn solid_border() -> (Sides<LengthPercentage>, Sides<BorderStyle>) {
    (Sides::all(LengthPercentage::Px(1.0)), Sides::all(BorderStyle::Solid))
}

/// The spans of each cell of row `row`, when the table spans cells: every
/// fourth row opens with a two-column cell, the next with a two-row cell
/// that the row after it leaves room for.
fn row_spans(row: u32, spans: bool) -> Vec<TableSpans> {
    let single = TableSpans::default();
    if !spans {
        return vec![single; COLUMNS as usize];
    }
    match row % 4 {
        0 => std::iter::once(TableSpans { columns: 2, rows: 1 })
            .chain(std::iter::repeat_n(single, COLUMNS as usize - 2))
            .collect(),
        1 => std::iter::once(TableSpans { columns: 1, rows: 2 })
            .chain(std::iter::repeat_n(single, COLUMNS as usize - 1))
            .collect(),
        2 => vec![single; COLUMNS as usize - 1],
        _ => vec![single; COLUMNS as usize],
    }
}

/// A table with a header row and `case.rows` body rows of text cells.
fn table_document(case: TableCase) -> (LayoutTree, NodeId) {
    let mut tree = LayoutTree::new();
    let root = tree.add_anonymous_node(
        computed_to_taffy(&block(Display::Block)),
        acacia_core::Entity::new(0, 1),
    );
    tree.set_root(root);
    let (border_width, border_style) = solid_border();
    let table_style = ComputedStyle {
        display: Display::Table,
        table_layout: case.layout,
        border_collapse: case.collapse,
        border_spacing: if case.collapse == BorderCollapse::Separate {
            [2.0, 2.0]
        } else {
            [0.0, 0.0]
        },
        width: if case.layout == TableLayout::Fixed {
            LengthPercentageAuto::Px(760.0)
        } else {
            LengthPercentageAuto::Auto
        },
        border_width: border_width.clone(),
        border_style: border_style.clone(),
        ..Default::default()
    };
    let table = part(&mut tree, root, &table_style, TableSpans::default());
    let head = part(
        &mut tree,
        table,
        &block(Display::TableHeaderGroup),
        TableSpans::default(),
    );
    let body = part(&mut tree, table, &block(Display::TableRowGroup), TableSpans::default());
    let cell_style = ComputedStyle {
        display: Display::TableCell,
        padding: Sides::all(LengthPercentage::Px(1.0)),
        border_width,
        border_style,
        ..Default::default()
    };
    let header = part(&mut tree, head, &block(Display::TableRow), TableSpans::default());
    for column in 0..COLUMNS {
        cell(&mut tree, header, &cell_style, TableSpans::default(), 1 + column % 2);
    }
    for row in 0..case.rows {
        let row_node = part(&mut tree, body, &block(Display::TableRow), TableSpans::default());
        for (column, spans) in row_spans(row, case.spans).into_iter().enumerate() {
            let words = 1 + (row * 5 + column as u32) % 6;
            cell(&mut tree, row_node, &cell_style, spans, words);
        }
    }
    (tree, table)
}

fn part(tree: &mut LayoutTree, parent: NodeId, style: &ComputedStyle, spans: TableSpans) -> NodeId {
    let node = tree.add_anonymous_node(computed_to_taffy(style), acacia_core::Entity::new(0, 1));
    tree.set_table_box(node, table_box(style, spans));
    tree.add_child(parent, node);
    node
}

fn cell(tree: &mut LayoutTree, row: NodeId, style: &ComputedStyle, spans: TableSpans, words: u32) {
    let cell = part(tree, row, style, spans);
    let text = tree.add_anonymous_node(
        computed_to_taffy(&block(Display::Block)),
        acacia_core::Entity::new(words, 1),
    );
    tree.add_child(cell, text);
}

fn table_case(rows: u32, layout: TableLayout, collapse: BorderCollapse, spans: bool) -> TableCase {
    TableCase {
        rows,
        layout,
        collapse,
        spans,
    }
}

fn table_cases(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    use BorderCollapse::{Collapse, Separate};
    use TableLayout::{Auto, Fixed};
    let mut group = c.benchmark_group("ui-layout/table");
    criterion_parameterized_cases!(
        group,
        [
            (
                "ui-layout.table.auto-separate.rows-40",
                table_case(40, Auto, Separate, false)
            ),
            (
                "ui-layout.table.auto-collapse-spans.rows-40",
                table_case(40, Auto, Collapse, true)
            ),
            (
                "ui-layout.table.fixed-separate.rows-200",
                table_case(200, Fixed, Separate, false)
            ),
            (
                "ui-layout.table.fixed-collapse-spans.rows-200",
                table_case(200, Fixed, Collapse, true)
            ),
        ],
        |b, &case: &TableCase| {
            b.iter_batched(
                || table_document(case),
                |(mut tree, table)| {
                    measure(&mut tree, 800.0);
                    black_box(tree.layout(table));
                },
                BatchSize::SmallInput,
            );
        },
    );
    group.finish();
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    inline_cases(c);
    table_cases(c);
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
