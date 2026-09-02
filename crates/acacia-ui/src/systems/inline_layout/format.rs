use std::collections::HashMap;

use acacia_ui_layout::LayoutResult;
use acacia_ui_style::TextAlign;
use acacia_ui_text::{
    prepare_inline_fragments, FontSystem, InlinePreparation, PreparedText, ShapedGlyph, ShapedLine,
    ShapedText, ShapingSpan, TextShaper,
};

use crate::canvas_state::UICanvasState;

use super::geometry::{
    expand_inline_rect, extend_bound, inline_parent_origin, resolve_dimension, sides_horizontal,
    sides_vertical, translate_shape, union_rects,
};
use super::is_inline_text_element;

pub(super) struct FormattedContext {
    intrinsic_size: [f32; 2],
    node_boxes: HashMap<u32, LayoutResult>,
    fragments: HashMap<u32, Vec<LayoutResult>>,
    shapes: HashMap<u32, ShapedText>,
}

#[derive(Clone)]
enum InlineItem {
    Text {
        node: u32,
        owners: Vec<u32>,
        /// The node's authored text and, once the group is prepared, the
        /// collapsed form the shaper sees plus the mapping back to it.
        text: PreparedText,
    },
    Box(u32),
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
    state: &'a UICanvasState,
    root: u32,
    width: f32,
    default_line_height: f32,
    lines: Vec<LineBox>,
    glyphs: Vec<PlacedGlyph>,
    boxes: Vec<PlacedBox>,
}

pub(super) fn format_context(
    state: &UICanvasState,
    root: u32,
    width: f32,
    font_system: &mut FontSystem,
) -> FormattedContext {
    let mut items = Vec::new();
    collect_items(state, root, root, &mut Vec::new(), &mut items);
    let root_style = &state.dom.node(root).computed_style;
    let default_line_height = root_style.line_height.resolve(root_style.font_size);
    let mut formatter = Formatter {
        state,
        root,
        width,
        default_line_height,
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
            InlineItem::Box(node) => {
                formatter.place_box(*node);
                cursor += 1;
            }
            InlineItem::Text { .. } => {
                let start = cursor;
                while cursor < items.len() && matches!(items[cursor], InlineItem::Text { .. }) {
                    cursor += 1;
                }
                let followed_by_box = matches!(items.get(cursor), Some(InlineItem::Box(_)));
                formatter.place_text_group(&mut items[start..cursor], followed_by_box, font_system);
            }
        }
    }

    formatter.finish()
}

pub(super) fn install_context(
    state: &mut UICanvasState,
    root: u32,
    context_layout: LayoutResult,
    mut formatted: FormattedContext,
) {
    let context_offset = [context_layout.x, context_layout.y];
    for rect in formatted.node_boxes.values_mut() {
        rect.x += context_offset[0];
        rect.y += context_offset[1];
    }
    for fragments in formatted.fragments.values_mut() {
        for fragment in fragments {
            fragment.x += context_offset[0];
            fragment.y += context_offset[1];
        }
    }
    for shape in formatted.shapes.values_mut() {
        translate_shape(shape, context_offset[0], context_offset[1]);
    }

    let global_boxes = formatted.node_boxes.clone();
    for (node, global) in &global_boxes {
        let parent_origin = inline_parent_origin(state, root, *node, &global_boxes);
        state.inline_layout.node_boxes.insert(
            *node,
            LayoutResult {
                x: global.x - parent_origin[0],
                y: global.y - parent_origin[1],
                width: global.width,
                height: global.height,
            },
        );
    }

    for (node, fragments) in formatted.fragments {
        let Some(global_box) = global_boxes.get(&node) else {
            continue;
        };
        state.inline_layout.fragments.insert(
            node,
            fragments
                .into_iter()
                .map(|fragment| LayoutResult {
                    x: fragment.x - global_box.x,
                    y: fragment.y - global_box.y,
                    width: fragment.width,
                    height: fragment.height,
                })
                .collect(),
        );
    }

    let managed_text: Vec<u32> = state
        .inline_layout
        .managed_by
        .iter()
        .filter_map(|(node, owner)| {
            (*owner == root && state.dom.node(*node).is_text()).then_some(*node)
        })
        .collect();
    for node in managed_text {
        state.shaped_text.remove(&node);
        state.shaped_text_keys.remove(&node);
        state.shaped_text_atlas_keys.remove(&node);
    }

    for (node, mut shape) in formatted.shapes {
        let Some(global_box) = global_boxes.get(&node) else {
            continue;
        };
        translate_shape(&mut shape, -global_box.x, -global_box.y);
        shape.width = global_box.width;
        shape.height = global_box.height;
        let text = state.dom.node(node).text().unwrap_or_default();
        let key = super::super::layout::text_measure_key(
            node,
            super::super::layout::width_bucket(context_layout.width),
            text,
            &state.dom.node(node).computed_style,
        );
        state.shaped_text.insert(node, shape);
        state.shaped_text_keys.insert(node, key);
        state.shaped_text_atlas_keys.remove(&node);
    }

    state
        .inline_layout
        .contexts
        .get_mut(&root)
        .expect("inline context must remain installed")
        .intrinsic_size = formatted.intrinsic_size;
}

impl Formatter<'_> {
    fn place_box(&mut self, node: u32) {
        let [width, height] = self.box_size(node);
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
            items,
            InlinePreparation {
                starts_after_content: self.current_line().width > 0.0,
                preserve_trailing_space,
            },
        );
        let mut shape = self.shape_items(items, self.remaining_width(), font_system);
        if shape.lines.len() > 1 && self.current_line().width > 0.0 {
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
                    .max(max_item_line_height(self.state, items));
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
        let spans: Vec<ShapingSpan<'_>> = items
            .iter()
            .filter_map(|item| {
                let InlineItem::Text { node, text, .. } = item else {
                    return None;
                };
                if text.is_empty() {
                    return None;
                }
                let style = &self.state.dom.node(*node).computed_style;
                Some(ShapingSpan {
                    text,
                    family: (style.font_family != "sans-serif")
                        .then_some(style.font_family.as_str()),
                    font_size: style.font_size,
                    line_height: style.line_height.resolve(style.font_size),
                    weight: style.font_weight,
                    metadata: *node as usize,
                })
            })
            .collect();
        let root_style = &self.state.dom.node(self.root).computed_style;
        let mut shaper = TextShaper::new(
            font_system,
            root_style.font_size,
            root_style.line_height.resolve(root_style.font_size),
        );
        shaper.shape_rich(font_system, &spans, width.max(0.0))
    }

    fn box_size(&self, node: u32) -> [f32; 2] {
        let fallback = self
            .state
            .dom
            .node(node)
            .taffy_node
            .map(|node| self.state.layout_tree.layout(node))
            .unwrap_or(LayoutResult {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            });
        let style = &self.state.dom.node(node).computed_style;
        let intrinsic = self
            .state
            .inline_layout
            .contexts
            .get(&node)
            .map(|context| context.intrinsic_size);
        let horizontal = sides_horizontal(style, self.width);
        let vertical = sides_vertical(style, self.width);
        let width = resolve_dimension(style.width, self.width)
            .unwrap_or_else(|| intrinsic.map_or(fallback.width, |size| size[0] + horizontal));
        let height = resolve_dimension(style.height, self.width)
            .unwrap_or_else(|| intrinsic.map_or(fallback.height, |size| size[1] + vertical));
        [width.max(0.0), height.max(0.0)]
    }

    fn finish(mut self) -> FormattedContext {
        if self.lines.len() == 1 && self.lines[0].height == 0.0 {
            self.lines[0].height = self.default_line_height;
        }
        self.apply_line_alignment();
        self.build_result()
    }

    fn apply_line_alignment(&mut self) {
        let align = self.state.dom.node(self.root).computed_style.text_align;
        for (line_index, line) in self.lines.iter().enumerate() {
            let remaining = (self.width - line.width).max(0.0);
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

    fn build_result(self) -> FormattedContext {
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
            if self.state.dom.node(node).is_element()
                && is_inline_text_element(&self.state.dom.node(node).tag)
            {
                rect =
                    expand_inline_rect(rect, &self.state.dom.node(node).computed_style, self.width);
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

fn collect_items(
    state: &UICanvasState,
    element: u32,
    root: u32,
    owners: &mut Vec<u32>,
    items: &mut Vec<InlineItem>,
) {
    for &child in &state.dom.node(element).children {
        if state.inline_layout.context_root(child) == Some(root) {
            if let Some(text) = state.dom.node(child).text() {
                items.push(InlineItem::Text {
                    node: child,
                    owners: owners.clone(),
                    text: PreparedText::verbatim(text),
                });
            } else {
                owners.push(child);
                collect_items(state, child, root, owners, items);
                owners.pop();
            }
        } else if state.inline_layout.box_owner.get(&child) == Some(&root) {
            items.push(InlineItem::Box(child));
        }
    }
}

/// Replace each text item's prepared form with the collapsed text the shaper
/// sees, keeping every prepared byte mapped to the authored bytes of its own
/// node so selection and caret positions stay expressible in source offsets.
fn prepare_text_items(items: &mut [InlineItem], options: InlinePreparation) {
    let prepared = {
        let sources: Vec<&str> = items
            .iter()
            .filter_map(|item| prepared_of(item).map(PreparedText::source))
            .collect();
        prepare_inline_fragments(&sources, options)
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
        InlineItem::Box(_) => None,
    }
}

fn max_item_line_height(state: &UICanvasState, items: &[InlineItem]) -> f32 {
    items
        .iter()
        .filter_map(|item| match item {
            InlineItem::Text { node, .. } => {
                let style = &state.dom.node(*node).computed_style;
                Some(style.line_height.resolve(style.font_size))
            }
            InlineItem::Box(_) => None,
        })
        .fold(0.0, f32::max)
}

fn shaped_line_width(line: &ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0, f32::max)
}
