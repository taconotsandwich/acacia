// Inline formatting contexts laid out by a delegate inside the layout pass
// (CSS 2.1 §9.4.2). The delegate here breaks 40px words onto 20px lines, so
// every expected size follows from the word count and the line width.

use std::collections::HashMap;

const WORD: f32 = 40.0;
const LINE: f32 = 20.0;
const ASCENT: f32 = 15.0;

/// Words of `WORD` pixels by DOM index, then each context's atomic
/// children placed one after another on a line of their own below them.
#[derive(Default)]
struct Words {
    words: HashMap<u32, u32>,
    atomics: HashMap<taffy::NodeId, Vec<taffy::NodeId>>,
    widths: Vec<(u32, InlineWidth)>,
    bands: Vec<Option<[f32; 2]>>,
    laid_out: Vec<AtomicLayout>,
}

impl InlineLayoutDelegate for Words {
    fn measure(
        &mut self,
        known: taffy::Size<Option<f32>>,
        _: taffy::Size<taffy::AvailableSpace>,
        _: taffy::NodeId,
        _: Option<&mut UINodeData>,
        _: &taffy::Style,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(0.0),
            height: known.height.unwrap_or(0.0),
        }
    }

    fn layout_inline(&mut self, context: &mut InlineContext<'_, '_, '_>) -> InlineOutput {
        let index = context.entity().index();
        self.widths.push((index, context.width()));
        self.bands.push(context.float_band(0.0, LINE));
        let count = self.words.get(&index).copied().unwrap_or(0);
        let line_width = context.width().line_width();
        let per_line = ((line_width / WORD).floor() as u32).max(1);
        let lines = count.div_ceil(per_line);
        let mut width = count.min(per_line) as f32 * WORD;
        let mut height = lines as f32 * LINE;
        let mut x = 0.0;
        let atomics = self.atomics.get(&context.node()).cloned().unwrap_or_default();
        let mut tallest = 0.0_f32;
        for atomic in &atomics {
            let laid_out = context.layout_atomic(self, *atomic, line_width);
            if context.performs_layout() {
                context.place_atomic(*atomic, [x, height], laid_out.size);
            }
            self.laid_out.push(laid_out);
            x += laid_out.size[0];
            tallest = tallest.max(laid_out.size[1]);
        }
        width = width.max(x);
        height += tallest;
        InlineOutput {
            width,
            height,
            first_baseline: (lines > 0).then_some(ASCENT),
            last_baseline: (lines > 0).then(|| (lines - 1) as f32 * LINE + ASCENT),
        }
    }
}

fn block_style(width: Option<f32>, height: Option<f32>) -> ComputedStyle {
    ComputedStyle {
        display: Display::Block,
        width: width.map_or(LengthPercentageAuto::Auto, LengthPercentageAuto::Px),
        height: height.map_or(LengthPercentageAuto::Auto, LengthPercentageAuto::Px),
        ..Default::default()
    }
}

/// An inline formatting context of `words` words under `parent`.
fn paragraph(tree: &mut LayoutTree, delegate: &mut Words, parent: taffy::NodeId, words: u32) -> taffy::NodeId {
    let index = delegate.words.len() as u32 + 1;
    delegate.words.insert(index, words);
    let node = tree.add_test_node(computed_to_taffy(&block_style(None, None)), index);
    tree.set_inline_context(node, true);
    tree.add_child(parent, node);
    node
}

fn rect(tree: &LayoutTree, node: taffy::NodeId) -> (f32, f32, f32, f32) {
    let r = tree.layout(node);
    (r.x(), r.y(), r.width(), r.height())
}

#[test]
fn an_inline_context_takes_the_height_of_its_lines_in_one_pass() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    // 10 words of 40px break 7 to a 300px line: two lines.
    let lines = paragraph(&mut tree, &mut words, root, 10);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert!(tree.is_inline_context(lines));
    assert_eq!(rect(&tree, lines), (0.0, 0.0, 300.0, 40.0));
    assert_eq!(rect(&tree, root), (0.0, 0.0, 300.0, 40.0));
    assert!(words.widths.contains(&(1, InlineWidth::Definite(300.0))));
    assert_eq!(tree.resolved_baseline(lines), Some(ASCENT));
}

#[test]
fn a_flex_item_inline_context_is_sized_from_its_min_and_max_content() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            width: LengthPercentageAuto::Px(300.0),
            ..Default::default()
        }),
        0,
    );
    // Ten words want 400px (max-content basis) and may shrink to 40px
    // (min-content); beside a 100px box that keeps its size they get the
    // 200px left and wrap five to a line there.
    let lines = paragraph(&mut tree, &mut words, root, 10);
    let fixed = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            flex_shrink: 0.0,
            ..block_style(Some(100.0), Some(10.0))
        }),
        0,
    );
    tree.add_child(root, fixed);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, lines), (0.0, 0.0, 200.0, 40.0));
    assert_eq!(rect(&tree, fixed).0, 200.0);
    assert!(words.widths.contains(&(1, InlineWidth::MaxContent)));
    assert!(words.widths.contains(&(1, InlineWidth::MinContent)));
}

#[test]
fn atomic_inlines_shrink_to_fit_and_sit_where_the_delegate_puts_them() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let lines = paragraph(&mut tree, &mut words, root, 2);
    let inline_block = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::InlineBlock,
            padding: Sides::all(LengthPercentage::Px(2.0)),
            ..Default::default()
        }),
        0,
    );
    tree.add_child(lines, inline_block);
    let content = tree.add_test_node(computed_to_taffy(&block_style(Some(30.0), Some(10.0))), 0);
    tree.add_child(inline_block, content);
    let image = tree.add_test_node(computed_to_taffy(&block_style(Some(16.0), Some(16.0))), 0);
    tree.add_child(lines, image);
    words.atomics.insert(lines, vec![inline_block, image]);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    // The inline-block wraps its 30px content and padding rather than
    // filling the 300px line (CSS 2.1 §10.3.9); both sit on the line the
    // delegate opened below the words.
    assert_eq!(rect(&tree, inline_block), (0.0, 20.0, 34.0, 14.0));
    assert_eq!(rect(&tree, content), (2.0, 2.0, 30.0, 10.0));
    assert_eq!(rect(&tree, image), (34.0, 20.0, 16.0, 16.0));
    assert_eq!(rect(&tree, lines), (0.0, 0.0, 300.0, 36.0));
}

#[test]
fn an_atomic_inline_reports_the_baseline_of_its_last_line_box() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let lines = paragraph(&mut tree, &mut words, root, 0);
    let inline_block = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::InlineBlock,
            width: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        }),
        0,
    );
    tree.add_child(lines, inline_block);
    words.atomics.insert(lines, vec![inline_block]);
    // Two words a line at 100px: the first paragraph takes one line, the
    // second two, so the last line box ends 20 + 20 + 15 from the top.
    paragraph(&mut tree, &mut words, inline_block, 2);
    paragraph(&mut tree, &mut words, inline_block, 4);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    let laid_out = words.laid_out.last().copied().expect("the inline-block was laid out");
    assert_eq!(laid_out.size, [100.0, 60.0]);
    assert_eq!(laid_out.last_baseline, Some(55.0));
    assert_eq!(laid_out.first_baseline, Some(ASCENT));
    assert_eq!(laid_out.margin, taffy::Rect::ZERO);
}

#[test]
fn a_line_beside_a_float_gets_the_stretch_the_float_leaves() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let float = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            float: acacia_ui_style::Float::Left,
            ..block_style(Some(100.0), Some(30.0))
        }),
        0,
    );
    tree.add_child(root, float);
    let lines = paragraph(&mut tree, &mut words, root, 3);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(words.bands.last().copied().flatten(), Some([100.0, 200.0]));
    assert_eq!(rect(&tree, lines).2, 300.0);
}

#[test]
fn margins_collapse_through_an_inline_context_without_lines() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let margin = |top: f32, bottom: f32| ComputedStyle {
        margin: Sides {
            top: LengthPercentageAuto::Px(top),
            bottom: LengthPercentageAuto::Px(bottom),
            ..Sides::all(LengthPercentageAuto::Px(0.0))
        },
        ..block_style(None, Some(10.0))
    };
    let first = tree.add_test_node(computed_to_taffy(&margin(0.0, 20.0)), 0);
    tree.add_child(root, first);
    paragraph(&mut tree, &mut words, root, 0);
    let second = tree.add_test_node(computed_to_taffy(&margin(30.0, 0.0)), 0);
    tree.add_child(root, second);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    // 20px and 30px collapse into 30px across the empty context (CSS 2.1
    // §8.3.1).
    assert_eq!(rect(&tree, second).1, 40.0);
}

#[test]
fn a_tree_measured_without_a_delegate_gives_an_inline_context_no_lines() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let lines = paragraph(&mut tree, &mut words, root, 10);
    tree.compute(800.0, 600.0);

    assert_eq!(rect(&tree, lines), (0.0, 0.0, 300.0, 0.0));
    tree.set_inline_context(lines, false);
    assert!(!tree.is_inline_context(lines));
}

#[test]
fn floated_children_are_skipped_when_finding_an_atomic_inlines_last_baseline() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let lines = paragraph(&mut tree, &mut words, root, 0);
    let inline_block = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::InlineBlock,
            width: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        }),
        0,
    );
    tree.add_child(lines, inline_block);
    words.atomics.insert(lines, vec![inline_block]);
    paragraph(&mut tree, &mut words, inline_block, 2);
    let floated_index = words.words.len() as u32 + 1;
    words.words.insert(floated_index, 4);
    let floated = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            float: acacia_ui_style::Float::Left,
            ..block_style(Some(80.0), None)
        }),
        floated_index,
    );
    tree.set_inline_context(floated, true);
    tree.add_child(inline_block, floated);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    let laid_out = words.laid_out.last().copied().expect("the inline-block was laid out");
    assert_eq!(laid_out.last_baseline, Some(ASCENT));
}

/// A block of `words` words of inline content under `parent`, as a label
/// holding text is built.
fn label(
    tree: &mut LayoutTree,
    delegate: &mut Words,
    parent: taffy::NodeId,
    style: ComputedStyle,
    words: u32,
) -> taffy::NodeId {
    let node = tree.add_test_node(computed_to_taffy(&style), 0);
    tree.add_child(parent, node);
    paragraph(tree, delegate, node, words);
    node
}

fn column_flex(align_items: acacia_ui_style::AlignItems) -> ComputedStyle {
    ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        align_items,
        ..block_style(Some(300.0), None)
    }
}

#[test]
fn a_column_flex_item_with_centred_text_is_as_wide_as_the_text() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&column_flex(acacia_ui_style::AlignItems::Center)), 0);
    let item = label(&mut tree, &mut words, root, block_style(None, None), 2);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, item), (110.0, 0.0, 80.0, 20.0));
}

#[test]
fn a_column_flex_item_with_start_aligned_text_is_as_wide_as_the_text() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&column_flex(acacia_ui_style::AlignItems::Start)), 0);
    let item = label(&mut tree, &mut words, root, block_style(None, None), 2);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, item), (0.0, 0.0, 80.0, 20.0));
}

#[test]
fn a_fit_content_block_with_text_is_as_wide_as_the_text() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let style = ComputedStyle {
        width: LengthPercentageAuto::FitContent,
        ..block_style(None, None)
    };
    let item = label(&mut tree, &mut words, root, style, 2);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, item), (0.0, 0.0, 80.0, 20.0));
}

#[test]
fn an_absolute_block_with_auto_width_and_text_is_as_wide_as_the_text() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            position: Position::Relative,
            ..block_style(Some(300.0), Some(100.0))
        }),
        0,
    );
    let mut style = ComputedStyle {
        position: Position::Absolute,
        ..block_style(None, None)
    };
    style.inset.left = LengthPercentageAuto::Px(10.0);
    style.inset.top = LengthPercentageAuto::Px(5.0);
    let item = label(&mut tree, &mut words, root, style, 2);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, item), (10.0, 5.0, 80.0, 20.0));
}

#[test]
fn a_float_with_auto_width_and_text_is_as_wide_as_the_text() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let style = ComputedStyle {
        float: acacia_ui_style::Float::Left,
        ..block_style(None, None)
    };
    let item = label(&mut tree, &mut words, root, style, 2);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, item), (0.0, 0.0, 80.0, 20.0));
}

#[test]
fn a_block_of_blocks_in_a_column_flex_is_as_wide_as_its_widest_block() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(computed_to_taffy(&column_flex(acacia_ui_style::AlignItems::Center)), 0);
    let item = tree.add_test_node(computed_to_taffy(&block_style(None, None)), 0);
    tree.add_child(root, item);
    let narrow = tree.add_test_node(computed_to_taffy(&block_style(Some(50.0), Some(10.0))), 0);
    tree.add_child(item, narrow);
    let wide = tree.add_test_node(computed_to_taffy(&block_style(Some(70.0), Some(10.0))), 0);
    tree.add_child(item, wide);
    tree.compute(800.0, 600.0);

    assert_eq!(rect(&tree, item), (115.0, 0.0, 70.0, 20.0));
    assert_eq!(rect(&tree, narrow).2, 50.0);
}

#[test]
fn a_block_flex_container_with_text_fills_its_container() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let style = ComputedStyle {
        display: Display::Flex,
        ..block_style(None, None)
    };
    let item = label(&mut tree, &mut words, root, style, 2);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, item).2, 300.0);
    assert_eq!(rect(&tree, tree.children(item)[0]).2, 80.0);
}

#[test]
fn an_inline_block_on_a_line_is_as_wide_as_its_content() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let lines = paragraph(&mut tree, &mut words, root, 0);
    let inline_block = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::InlineBlock,
            ..Default::default()
        }),
        0,
    );
    tree.add_child(lines, inline_block);
    words.atomics.insert(lines, vec![inline_block]);
    paragraph(&mut tree, &mut words, inline_block, 2);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, inline_block).2, 80.0);
    assert_eq!(rect(&tree, lines).2, 300.0);
}

#[test]
fn a_grid_item_aligned_to_the_start_is_as_wide_as_its_text() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Grid,
            justify_items: acacia_ui_style::AlignItems::Start,
            ..block_style(Some(300.0), None)
        }),
        0,
    );
    let item = label(&mut tree, &mut words, root, block_style(None, None), 2);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, item).2, 80.0);
}

#[test]
fn a_row_flex_item_with_text_is_as_wide_as_the_text() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            ..block_style(Some(300.0), None)
        }),
        0,
    );
    let item = label(&mut tree, &mut words, root, block_style(None, None), 2);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, item).2, 80.0);
}

#[test]
fn empty_atomic_inline_synthesizes_margin_box_bottom_and_scroll_rules_match_css_align() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&block_style(Some(300.0), None)), 0);
    let lines = paragraph(&mut tree, &mut words, root, 0);

    let empty_flex = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::InlineFlex,
            height: LengthPercentageAuto::Px(50.0),
            width: LengthPercentageAuto::Px(20.0),
            margin: Sides {
                top: LengthPercentageAuto::Px(20.0),
                bottom: LengthPercentageAuto::Px(20.0),
                ..Sides::all(LengthPercentageAuto::Px(0.0))
            },
            ..Default::default()
        }),
        0,
    );
    tree.add_child(lines, empty_flex);

    let scroll_block_wrap = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::InlineBlock,
            ..Default::default()
        }),
        0,
    );
    tree.add_child(lines, scroll_block_wrap);
    let scroll_block = label(
        &mut tree,
        &mut words,
        scroll_block_wrap,
        ComputedStyle {
            display: Display::Block,
            overflow_x: Overflow::Hidden,
            overflow_y: Overflow::Hidden,
            margin: Sides {
                bottom: LengthPercentageAuto::Px(20.0),
                ..Sides::all(LengthPercentageAuto::Px(0.0))
            },
            ..block_style(None, None)
        },
        1,
    );
    let _ = scroll_block;

    let scroll_flex_wrap = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::InlineBlock,
            ..Default::default()
        }),
        0,
    );
    tree.add_child(lines, scroll_flex_wrap);
    let scroll_flex = label(
        &mut tree,
        &mut words,
        scroll_flex_wrap,
        ComputedStyle {
            display: Display::Flex,
            overflow_x: Overflow::Hidden,
            overflow_y: Overflow::Hidden,
            margin: Sides {
                bottom: LengthPercentageAuto::Px(20.0),
                ..Sides::all(LengthPercentageAuto::Px(0.0))
            },
            ..block_style(None, None)
        },
        1,
    );
    let _ = scroll_flex;

    words
        .atomics
        .insert(lines, vec![empty_flex, scroll_block_wrap, scroll_flex_wrap]);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    let len = words.laid_out.len();
    let flex_empty_layout = words.laid_out[len - 3];
    let block_scroll_layout = words.laid_out[len - 2];
    let flex_scroll_layout = words.laid_out[len - 1];
    assert_eq!(flex_empty_layout.last_baseline, Some(70.0));
    assert_eq!(block_scroll_layout.last_baseline, Some(40.0));
    assert_eq!(flex_scroll_layout.last_baseline, Some(ASCENT));
}

#[test]
fn wrapped_fit_content_inline_context_uses_available_width() {
    let mut tree = LayoutTree::new();
    let mut words = Words::default();
    let root = tree.add_test_node(computed_to_taffy(&column_flex(acacia_ui_style::AlignItems::Center)), 0);
    // 10 words of 40px = 400px max-content > 300px available; lines wrap at 280px
    // (7 words), but shrink-to-fit width is max(40, min(400, 300)) = 300px.
    let item = label(&mut tree, &mut words, root, block_style(None, None), 10);
    tree.compute_with_inline(800.0, 600.0, &mut words);

    assert_eq!(rect(&tree, item), (0.0, 0.0, 300.0, 40.0));
}
