use std::collections::HashMap;

use acacia_ui_layout::LayoutResult;
use acacia_ui_style::{FontSizeFit, TextAlign, TextOverflow};
use acacia_ui_text::{
    BreakPolicy, FontSystem, InlineFragment, InlinePreparation, LineBreaks, LineOverflow,
    PreparedText, ShapedGlyph, ShapedLine, ShapedText, ShapingSpan, TextShaper, decoration,
    fitted_size, prepare_inline_fragments,
};

use crate::mounted::MountedUiInstance;

use super::geometry::{expand_inline_rect, extend_bound, union_rects};
use crate::systems::layout::font_style;
use acacia_ui_core::dom::is_inline_text_element;

#[derive(Clone, Default)]
pub(super) struct FormattedContext {
    pub(super) intrinsic_size: [f32; 2],
    pub(super) node_boxes: HashMap<u32, LayoutResult>,
    pub(super) fragments: HashMap<u32, Vec<LayoutResult>>,
    pub(super) shapes: HashMap<u32, ShapedText>,
}

#[derive(Clone)]
pub(super) enum InlineItem {
    Text {
        node: u32,
        owners: Vec<u32>,
        /// The node's authored text and, once the group is prepared, the
        /// collapsed form the shaper sees plus the mapping back to it.
        text: PreparedText,
    },
    /// A box on the lines, at the size it takes there.
    Box { node: u32, size: [f32; 2] },
}

struct PlacedGlyph {
    node: u32,
    owners: Vec<u32>,
    line: usize,
    source_line: usize,
    line_rtl: bool,
    baseline: f32,
    glyph: ShapedGlyph,
}

struct PlacedBox {
    node: u32,
    line: usize,
    rect: LayoutResult,
}

struct NodeShapeLine {
    baseline: f32,
    source_line: usize,
    rtl: bool,
    glyphs: Vec<ShapedGlyph>,
}

#[derive(Clone, Copy)]
struct LineBox {
    y: f32,
    width: f32,
    height: f32,
}

struct Formatter<'a> {
    state: &'a MountedUiInstance,
    root: u32,
    width: f32,
    /// Where lines may break to fit `width`. CSS puts line breaking under the
    /// block container's control, so the context root's `white-space`,
    /// `overflow-wrap` and `word-break` decide it for the whole context.
    breaks: BreakPolicy,
    default_line_height: f32,
    /// What every text size in the context is multiplied by: 1 unless the
    /// root's `font-size-fit` resized the context's text to fit `width`.
    scale: f32,
    /// Whether a line the root's `text-overflow` would cut is cut. A fit is
    /// searched for on whole lines, since a cut line always fits.
    elide: bool,
    lines: Vec<LineBox>,
    glyphs: Vec<PlacedGlyph>,
    boxes: Vec<PlacedBox>,
}

/// `root`'s lines at `width`.
///
/// Under the root's `font-size-fit` every text in the context is scaled by one
/// factor: the one that puts the root's own size at the largest size in the
/// range at which the widest line fits `width`, so spans of other sizes keep
/// their proportion to it. The boxes between the text keep their size.
pub(super) fn format_context(
    state: &MountedUiInstance,
    root: u32,
    width: f32,
    items: Vec<InlineItem>,
    font_system: &mut FontSystem,
) -> FormattedContext {
    let root_style = state.style(root);
    let font_size = root_style.font_size;
    let FontSizeFit::Range { min, max } = root_style.font_size_fit else {
        return format_scaled(state, root, width, items, 1.0, true, font_system);
    };
    if font_size <= 0.0 {
        return format_scaled(state, root, width, items, 1.0, true, font_system);
    }
    let fits = |formatted: &FormattedContext| formatted.intrinsic_size[0] <= width;
    let (size, whole) = fitted_size(min, max, fits, |size| {
        let scale = size / font_size;
        format_scaled(state, root, width, items.clone(), scale, false, font_system)
    });
    // Only a text too wide at the smallest size has a line left to cut.
    if fits(&whole) || root_style.text_overflow == TextOverflow::Clip {
        return whole;
    }
    format_scaled(
        state,
        root,
        width,
        items,
        size / font_size,
        true,
        font_system,
    )
}

fn format_scaled(
    state: &MountedUiInstance,
    root: u32,
    width: f32,
    mut items: Vec<InlineItem>,
    scale: f32,
    elide: bool,
    font_system: &mut FontSystem,
) -> FormattedContext {
    let root_style = state.style(root);
    let default_line_height = root_style.line_height.resolve(root_style.font_size * scale);
    let mut formatter = Formatter {
        state,
        root,
        width,
        breaks: BreakPolicy::resolve(
            root_style.white_space,
            root_style.overflow_wrap,
            root_style.word_break,
        ),
        default_line_height,
        scale,
        elide,
        lines: vec![LineBox {
            y: 0.0,
            width: 0.0,
            height: 0.0,
        }],
        glyphs: Vec::new(),
        boxes: Vec::new(),
    };

    let mut cursor = 0;
    while cursor < items.len() {
        match &items[cursor] {
            InlineItem::Box { node, size } => {
                formatter.place_box(*node, *size);
                cursor += 1;
            }
            InlineItem::Text { .. } => {
                let start = cursor;
                while cursor < items.len() && matches!(items[cursor], InlineItem::Text { .. }) {
                    cursor += 1;
                }
                let followed_by_box = matches!(items.get(cursor), Some(InlineItem::Box { .. }));
                formatter.place_text_group(&mut items[start..cursor], followed_by_box, font_system);
            }
        }
    }

    formatter.finish(font_system)
}

impl Formatter<'_> {
    fn place_box(&mut self, node: u32, [width, height]: [f32; 2]) {
        if self.current_line().width > 0.0
            && width > (self.width - self.current_line().width).max(0.0)
        {
            self.start_line();
        }
        let line = self.lines.len() - 1;
        let x = self.current_line().width;
        let y = self.current_line().y;
        self.current_line_mut().width += width;
        self.current_line_mut().height = self.current_line().height.max(height);
        self.boxes.push(PlacedBox {
            node,
            line,
            rect: LayoutResult {
                x,
                y,
                width,
                height,
            },
        });
    }

    fn place_text_group(
        &mut self,
        items: &mut [InlineItem],
        preserve_trailing_space: bool,
        font_system: &mut FontSystem,
    ) {
        prepare_text_items(
            self.state,
            items,
            InlinePreparation {
                starts_after_content: self.current_line().width > 0.0,
                preserve_trailing_space,
            },
        );
        let mut shape = self.shape_items(items, self.remaining_width(), font_system);
        if wrapped(&shape) && self.current_line().width > 0.0 {
            self.start_line();
            shape = self.shape_items(items, self.width, font_system);
        }

        if shape.lines.is_empty() {
            if items
                .iter()
                .any(|item| prepared_of(item).is_some_and(|text| !text.is_empty()))
            {
                self.current_line_mut().height = self
                    .current_line()
                    .height
                    .max(max_item_line_height(self.state, items, self.scale));
            }
            return;
        }

        for (line_offset, shaped_line) in shape.lines.into_iter().enumerate() {
            if line_offset > 0 {
                self.start_line();
            }
            let line = self.lines.len() - 1;
            let base_x = self.current_line().width;
            let line_width = shaped_line_width(&shaped_line);
            self.current_line_mut().width = base_x + line_width;
            self.current_line_mut().height = self
                .current_line()
                .height
                .max(shaped_line.line_height.max(self.default_line_height));
            let line_top = self.current_line().y;
            let baseline = line_top + shaped_line.y - shaped_line.top;
            let source_line = shaped_line.source_line;
            let line_rtl = shaped_line.rtl;
            for mut glyph in shaped_line.glyphs {
                let node = glyph.metadata as u32;
                glyph.layout_x += base_x;
                glyph.x += base_x;
                glyph.y = line_top + glyph.y - shaped_line.top;
                self.glyphs.push(PlacedGlyph {
                    node,
                    owners: owners_for(items, node),
                    line,
                    source_line,
                    line_rtl,
                    baseline,
                    glyph,
                });
            }
        }
    }

    fn shape_items(
        &self,
        items: &[InlineItem],
        width: f32,
        font_system: &mut FontSystem,
    ) -> ShapedText {
        #[cfg(any(test, feature = "test-support"))]
        for item in items {
            if let InlineItem::Text { node, .. } = item {
                crate::test_support::record(crate::test_support::Work::Shape(*node));
            }
        }
        let spans: Vec<ShapingSpan<'_>> = items
            .iter()
            .filter_map(|item| {
                let InlineItem::Text { node, text, .. } = item else {
                    return None;
                };
                if text.is_empty() {
                    return None;
                }
                let style = self.state.style(*node);
                let font_size = style.font_size * self.scale;
                Some(ShapingSpan {
                    text,
                    family: (style.font_family != "sans-serif")
                        .then_some(style.font_family.as_str()),
                    font_size,
                    line_height: style.line_height.resolve(font_size),
                    weight: style.font_weight,
                    style: font_style(style),
                    letter_spacing: style.letter_spacing.resolve(),
                    word_spacing: style.word_spacing.resolve(),
                    metadata: *node as usize,
                })
            })
            .collect();
        let root_style = self.state.style(self.root);
        let root_size = root_style.font_size * self.scale;
        let mut shaper = TextShaper::new(
            font_system,
            root_size,
            root_style.line_height.resolve(root_size),
        );
        let overflow = self.line_overflow(width);
        let width = if self.breaks.breaks == LineBreaks::None {
            f32::INFINITY
        } else {
            width.max(0.0)
        };
        shaper.shape_rich(
            font_system,
            &spans,
            self.breaks,
            super::super::layout::text_direction(root_style),
            overflow,
            width,
        )
    }

    /// What the context root does with a line that does not fit `width`, which
    /// is the space this group of text has on the line it starts on. Like line
    /// breaking, how a line ends is the block container's decision, so the root
    /// states it for the whole context.
    fn line_overflow(&self, width: f32) -> LineOverflow {
        match self.state.style(self.root).text_overflow {
            TextOverflow::Ellipsis if self.elide => LineOverflow::Ellipsis {
                width: width.max(0.0),
            },
            _ => LineOverflow::Clip,
        }
    }

    fn finish(mut self, font_system: &mut FontSystem) -> FormattedContext {
        self.apply_line_alignment();
        self.build_result(font_system)
    }

    fn apply_line_alignment(&mut self) {
        let align = self.state.style(self.root).text_align;
        for (line_index, line) in self.lines.iter().enumerate() {
            let remaining = if self.width.is_finite() {
                (self.width - line.width).max(0.0)
            } else {
                0.0
            };
            let offset = match align {
                TextAlign::Center => remaining * 0.5,
                TextAlign::Right => remaining,
                TextAlign::Left | TextAlign::Justify => 0.0,
            };
            for glyph in self
                .glyphs
                .iter_mut()
                .filter(|glyph| glyph.line == line_index)
            {
                glyph.glyph.layout_x += offset;
                glyph.glyph.x += offset;
            }
            for placed in self
                .boxes
                .iter_mut()
                .filter(|placed| placed.line == line_index)
            {
                placed.rect.x += offset;
                placed.rect.y = line.y + (line.height - placed.rect.height).max(0.0);
            }
        }
    }

    fn build_result(self, font_system: &mut FontSystem) -> FormattedContext {
        let mut bounds: HashMap<(u32, usize), LayoutResult> = HashMap::new();
        for glyph in &self.glyphs {
            let line = self.lines[glyph.line];
            let rect = LayoutResult {
                x: glyph.glyph.layout_x,
                y: line.y,
                width: glyph.glyph.advance_width,
                height: line.height,
            };
            extend_bound(&mut bounds, (glyph.node, glyph.line), rect);
            for &owner in &glyph.owners {
                extend_bound(&mut bounds, (owner, glyph.line), rect);
            }
        }
        for placed in &self.boxes {
            extend_bound(&mut bounds, (placed.node, placed.line), placed.rect);
        }

        let mut fragments: HashMap<u32, Vec<(usize, LayoutResult)>> = HashMap::new();
        for ((node, line), mut rect) in bounds {
            if node != self.root
                && self.state.dom().node(node).is_element()
                && is_inline_text_element(&self.state.dom().node(node).tag)
            {
                rect = expand_inline_rect(rect, self.state.style(node), self.width);
            }
            fragments.entry(node).or_default().push((line, rect));
        }

        let mut node_boxes = HashMap::new();
        let fragments = fragments
            .into_iter()
            .map(|(node, mut entries)| {
                entries.sort_by_key(|(line, _)| *line);
                let rects: Vec<LayoutResult> = entries.into_iter().map(|(_, rect)| rect).collect();
                if let Some(union) = union_rects(&rects) {
                    node_boxes.insert(node, union);
                }
                (node, rects)
            })
            .collect();

        let mut shape_lines: HashMap<(u32, usize), NodeShapeLine> = HashMap::new();
        for placed in self.glyphs {
            let entry = shape_lines
                .entry((placed.node, placed.line))
                .or_insert_with(|| NodeShapeLine {
                    baseline: placed.baseline,
                    source_line: placed.source_line,
                    rtl: placed.line_rtl,
                    glyphs: Vec::new(),
                });
            entry.glyphs.push(placed.glyph);
        }
        let mut per_node: HashMap<u32, Vec<(usize, ShapedLine)>> = HashMap::new();
        for ((node, line), mut shape_line) in shape_lines {
            shape_line
                .glyphs
                .sort_by(|left, right| left.x.total_cmp(&right.x));
            let line_box = self.lines[line];
            per_node.entry(node).or_default().push((
                line,
                ShapedLine {
                    // The rules go where the glyphs ended up: this context
                    // moved them onto its own lines and aligned them, so the
                    // ones the shaper placed no longer describe this line.
                    decorations: decoration::line_runs(
                        &shape_line.glyphs,
                        shape_line.baseline,
                        font_system,
                    ),
                    glyphs: shape_line.glyphs,
                    source_line: shape_line.source_line,
                    rtl: shape_line.rtl,
                    top: line_box.y,
                    y: shape_line.baseline,
                    line_height: line_box.height,
                },
            ));
        }
        let shapes = per_node
            .into_iter()
            .map(|(node, mut lines)| {
                lines.sort_by_key(|(line, _)| *line);
                let lines: Vec<ShapedLine> = lines.into_iter().map(|(_, line)| line).collect();
                let width = lines.iter().map(shaped_line_width).fold(0.0f32, f32::max);
                let height = lines.last().map_or(0.0, |line| line.top + line.line_height);
                (
                    node,
                    ShapedText {
                        lines,
                        width,
                        height,
                        stroke_width: 0.0,
                        ranges: Vec::new(),
                    },
                )
            })
            .collect();

        let intrinsic_width = self.lines.iter().map(|line| line.width).fold(0.0, f32::max);
        let intrinsic_height = self.lines.last().map_or(0.0, |line| line.y + line.height);
        FormattedContext {
            intrinsic_size: [intrinsic_width, intrinsic_height],
            node_boxes,
            fragments,
            shapes,
        }
    }

    fn start_line(&mut self) {
        let previous = *self.current_line();
        let height = previous.height.max(self.default_line_height);
        self.lines.push(LineBox {
            y: previous.y + height,
            width: 0.0,
            height: 0.0,
        });
    }

    fn remaining_width(&self) -> f32 {
        (self.width - self.current_line().width).max(0.0)
    }

    fn current_line(&self) -> &LineBox {
        self.lines.last().expect("formatter always owns one line")
    }

    fn current_line_mut(&mut self) -> &mut LineBox {
        self.lines
            .last_mut()
            .expect("formatter always owns one line")
    }
}

/// Replace each text item's prepared form with the collapsed text the shaper
/// sees, keeping every prepared byte mapped to the authored bytes of its own
/// node so selection and caret positions stay expressible in source offsets.
fn prepare_text_items(
    state: &MountedUiInstance,
    items: &mut [InlineItem],
    options: InlinePreparation,
) {
    let prepared = {
        let fragments: Vec<InlineFragment<'_>> = items
            .iter()
            .filter_map(|item| {
                let InlineItem::Text { node, text, .. } = item else {
                    return None;
                };
                let style = state.style(*node);
                Some(InlineFragment {
                    text: text.source(),
                    white_space: style.white_space,
                    text_transform: style.text_transform,
                })
            })
            .collect();
        prepare_inline_fragments(&fragments, options)
    };
    let mut prepared = prepared.into_iter();
    for item in items.iter_mut() {
        let InlineItem::Text { text, .. } = item else {
            continue;
        };
        let Some(next) = prepared.next() else {
            break;
        };
        *text = next;
    }
}

/// Whether the shape broke a line to fit the width rather than only where the
/// source said to break. Lines produced by wrapping share the source line they
/// came from; a preserved break starts a new one.
fn wrapped(shape: &ShapedText) -> bool {
    shape
        .lines
        .windows(2)
        .any(|pair| pair[0].source_line == pair[1].source_line)
}

fn owners_for(items: &[InlineItem], node: u32) -> Vec<u32> {
    items
        .iter()
        .find_map(|item| match item {
            InlineItem::Text {
                node: candidate,
                owners,
                ..
            } if *candidate == node => Some(owners.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn prepared_of(item: &InlineItem) -> Option<&PreparedText> {
    match item {
        InlineItem::Text { text, .. } => Some(text),
        InlineItem::Box { .. } => None,
    }
}

fn max_item_line_height(state: &MountedUiInstance, items: &[InlineItem], scale: f32) -> f32 {
    items
        .iter()
        .filter_map(|item| match item {
            InlineItem::Text { node, .. } => {
                let style = state.style(*node);
                Some(style.line_height.resolve(style.font_size * scale))
            }
            InlineItem::Box { .. } => None,
        })
        .fold(0.0, f32::max)
}

fn shaped_line_width(line: &ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0, f32::max)
}
