//! Text run and selection derivation for mounted text inputs and textareas.
//!
//! Each text field publishes one `TextRun` child per visual line (or one empty
//! run when the field is empty) with grapheme-cluster byte lengths, positions
//! and advance widths in physical window pixels, plus its current anchor/focus
//! selection mapped onto those runs.

use acacia_core::{Entity, Rect};
use acacia_text::Direction;
use acacia_text::{ShapedLine, TextAffinity, TextFieldState, TextSelection, clamp_grapheme_boundary};
use acacia_ui_api::UIElementId;
use acacia_ui_style::Transform;
use acacia_window::{
    WindowAccessibilityActions, WindowAccessibilityNode, WindowAccessibilityNodeId, WindowAccessibilityRole,
    WindowAccessibilityTextDirection, WindowAccessibilityTextPosition, WindowAccessibilityTextRun,
    WindowAccessibilityTextSelection, WindowAccessibilityValue,
};

use crate::ecs_dom::UITreeView;
use crate::mounted::MountedUIInstance;
use crate::systems::controls::{self, field_scroll, field_variant};

use super::{AccessibilityNodeIds, PublishedTextRun};

/// Built text runs and selection for one mounted text field.
pub(super) struct FieldTextRuns {
    pub(super) multiline: bool,
    pub(super) run_nodes: Vec<WindowAccessibilityNode>,
    pub(super) selection: WindowAccessibilityTextSelection,
}

struct BuiltRun {
    id: WindowAccessibilityNodeId,
    byte_start: usize,
    byte_end: usize,
    ends_with_newline: bool,
    character_lengths: Vec<u8>,
    node: WindowAccessibilityNode,
}

/// Derive the `TextRun` child nodes and `WindowAccessibilityTextSelection` for
/// `control` (which must be a text input or textarea).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_field_text_runs(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    owner: UIElementId,
    control: Entity,
    node_bounds: [f32; 4],
    origin: [f32; 2],
    horizontal: f32,
    vertical: f32,
    ids: &mut AccessibilityNodeIds,
) -> FieldTextRuns {
    let multiline = field_variant::is_multiline(view, control);
    let is_password = field_variant::is_password(view, control);
    let raw_value = view.direct_text_content(control).unwrap_or_default();
    let published_text = if is_password {
        acacia_text::mask_text(&raw_value)
    } else {
        raw_value.clone()
    };

    let (layout, transform) = match controls::text_input_layout(view, state, control) {
        Some((rect, transform)) => {
            let scrolled = field_scroll::scrolled(&rect, field_scroll::field_scroll(view, state, control, &rect));
            (scrolled, transform)
        }
        None => (
            Rect {
                x: node_bounds[0],
                y: node_bounds[1],
                width: node_bounds[2],
                height: node_bounds[3],
            },
            Transform::IDENTITY,
        ),
    };

    // Only read glyph metrics from `UITextState` when it was shaped for the
    // exact committed (or masked) text we are publishing; placeholder shapes
    // and active IME preedits do not match `published_text`.
    let shaped = view
        .shaped_text_key(control)
        .filter(|key| key.text == published_text)
        .and_then(|_| view.shaped_text(control));

    let style = view.style(control);
    let align = style.text_align;
    let default_line_height = view.line_height(style, style.font_size).max(1.0);
    let default_direction = match style.direction {
        Direction::Rtl => WindowAccessibilityTextDirection::RightToLeft,
        Direction::Ltr => WindowAccessibilityTextDirection::LeftToRight,
    };

    let mut runs: Vec<BuiltRun> = Vec::new();
    let mut next_fallback_top = layout.y;
    let mut para_offset = 0usize;

    for (source_line_idx, part) in published_text.split('\n').enumerate() {
        let para_start = para_offset;
        let para_end = para_offset + part.len();
        let has_newline = para_end < published_text.len();
        para_offset = para_end + usize::from(has_newline);

        let shaped_lines: Vec<&ShapedLine> = shaped
            .map(|shape| {
                shape
                    .lines
                    .iter()
                    .filter(|line| line.source_line == source_line_idx)
                    .collect()
            })
            .unwrap_or_default();

        if shaped_lines.is_empty() {
            let run_end = para_end + usize::from(has_newline);
            let run_text = &published_text[para_start..run_end];
            let clusters = grapheme_ranges(run_text);
            let character_lengths: Vec<u8> = clusters.iter().map(|&(s, e)| (e - s) as u8).collect();
            let character_positions = vec![0.0; character_lengths.len()];
            let character_widths = vec![0.0; character_lengths.len()];
            let origin_x = layout.x + controls::text_align_offset_x(align, layout.width, 0.0);
            let bounds_canvas = transform.map_rect([origin_x, next_fallback_top, 0.0, default_line_height]);
            next_fallback_top += default_line_height;

            let run_index = runs.len();
            let id = ids.register_text_run(
                owner,
                run_index,
                PublishedTextRun {
                    owner,
                    byte_start: para_start,
                    character_lengths: character_lengths.clone(),
                    ends_with_newline: has_newline,
                    continued_on_next_line: false,
                },
            );
            let node = text_run_node(
                id,
                run_text.to_owned(),
                to_physical_bounds(bounds_canvas, origin, horizontal, vertical),
                WindowAccessibilityTextRun {
                    direction: default_direction,
                    character_lengths: character_lengths.clone(),
                    character_positions,
                    character_widths,
                },
            );
            runs.push(BuiltRun {
                id,
                byte_start: para_start,
                byte_end: run_end,
                ends_with_newline: has_newline,
                character_lengths,
                node,
            });
            continue;
        }

        let mut cursor = para_start;
        let line_count = shaped_lines.len();
        for (idx, line) in shaped_lines.into_iter().enumerate() {
            let is_last = idx + 1 == line_count;
            let line_start = cursor;
            let raw_line_end = if is_last {
                para_end
            } else {
                line.source_span()
                    .map_or(cursor, |span| span.end.clamp(cursor, para_end))
            };
            let line_end = clamp_grapheme_boundary(&published_text, raw_line_end).clamp(line_start, para_end);
            cursor = line_end;

            let ends_with_newline = is_last && has_newline;
            let run_end = if ends_with_newline { para_end + 1 } else { line_end };
            let run_text = &published_text[line_start..run_end];

            let line_width = controls::shaped_line_width(line);
            let origin_x = layout.x + controls::text_align_offset_x(align, layout.width, line_width);
            let line_top = layout.y + line.top;
            let line_height = line.line_height.max(1.0);
            next_fallback_top = line_top + line_height;
            let bounds_canvas = transform.map_rect([origin_x, line_top, line_width, line_height]);

            let direction = if line.rtl {
                WindowAccessibilityTextDirection::RightToLeft
            } else {
                WindowAccessibilityTextDirection::LeftToRight
            };

            let clusters = grapheme_ranges(run_text);
            let mut character_lengths = Vec::with_capacity(clusters.len());
            let mut character_positions = Vec::with_capacity(clusters.len());
            let mut character_widths = Vec::with_capacity(clusters.len());

            for &(rel_start, rel_end) in &clusters {
                let abs_start = line_start + rel_start;
                let abs_end = line_start + rel_end;
                character_lengths.push((rel_end - rel_start) as u8);
                if ends_with_newline && abs_start == para_end {
                    character_positions.push(line_width * horizontal);
                    character_widths.push(0.0);
                } else {
                    let edge_a = line.caret_offset_x(&published_text, abs_start);
                    let edge_b = line.caret_offset_x(&published_text, abs_end);
                    let left = edge_a.min(edge_b);
                    let right = edge_a.max(edge_b);
                    let width = (right - left).max(0.0);
                    let pos = if line.rtl {
                        (line_width - right).max(0.0)
                    } else {
                        left.max(0.0)
                    };
                    character_positions.push(pos * horizontal);
                    character_widths.push(width * horizontal);
                }
            }

            let run_index = runs.len();
            let id = ids.register_text_run(
                owner,
                run_index,
                PublishedTextRun {
                    owner,
                    byte_start: line_start,
                    character_lengths: character_lengths.clone(),
                    ends_with_newline,
                    continued_on_next_line: !is_last,
                },
            );
            let node = text_run_node(
                id,
                run_text.to_owned(),
                to_physical_bounds(bounds_canvas, origin, horizontal, vertical),
                WindowAccessibilityTextRun {
                    direction,
                    character_lengths: character_lengths.clone(),
                    character_positions,
                    character_widths,
                },
            );
            runs.push(BuiltRun {
                id,
                byte_start: line_start,
                byte_end: run_end,
                ends_with_newline,
                character_lengths,
                node,
            });
        }
    }

    ids.retire_excess_text_runs(owner, runs.len());

    let raw_selection = view
        .field(control)
        .map_or_else(TextSelection::default, TextFieldState::selection)
        .clamped(&raw_value);
    let anchor_byte = if is_password {
        acacia_text::masked_offset(&raw_value, raw_selection.anchor())
    } else {
        raw_selection.anchor()
    };
    let focus_byte = if is_password {
        acacia_text::masked_offset(&raw_value, raw_selection.caret())
    } else {
        raw_selection.caret()
    };

    let anchor = byte_to_text_position(&runs, anchor_byte, TextAffinity::Downstream);
    let focus = byte_to_text_position(&runs, focus_byte, raw_selection.affinity());

    FieldTextRuns {
        multiline,
        run_nodes: runs.into_iter().map(|run| run.node).collect(),
        selection: WindowAccessibilityTextSelection { anchor, focus },
    }
}

fn to_physical_bounds(bounds: [f32; 4], origin: [f32; 2], horizontal: f32, vertical: f32) -> [f32; 4] {
    [
        origin[0] + bounds[0] * horizontal,
        origin[1] + bounds[1] * vertical,
        bounds[2] * horizontal,
        bounds[3] * vertical,
    ]
}

fn text_run_node(
    id: WindowAccessibilityNodeId,
    text: String,
    bounds: [f32; 4],
    text_run: WindowAccessibilityTextRun,
) -> WindowAccessibilityNode {
    WindowAccessibilityNode {
        table: None,
        level: None,
        id,
        role: WindowAccessibilityRole::TextRun,
        name: None,
        description: None,
        value: WindowAccessibilityValue::Text(text),
        bounds,
        children: Vec::new(),
        active_descendant: None,
        modal: false,
        disabled: false,
        read_only: false,
        selected: false,
        expanded: None,
        orientation: None,
        text_run: Some(text_run),
        text_selection: None,
        actions: WindowAccessibilityActions::default(),
    }
}

/// Partition `text` into extended grapheme cluster byte ranges, splitting any
/// cluster longer than `u8::MAX` bytes on `char` boundaries so every length
/// fits in `WindowAccessibilityTextRun::character_lengths`.
fn grapheme_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut cursor = 0usize;
    while cursor < text.len() {
        let mut end = text.len();
        for (rel, _) in text[cursor..].char_indices().skip(1) {
            let candidate = cursor + rel;
            if clamp_grapheme_boundary(text, candidate) == candidate {
                end = candidate;
                break;
            }
        }
        if end - cursor <= usize::from(u8::MAX) {
            ranges.push((cursor, end));
        } else {
            let slice = &text[cursor..end];
            for (rel, ch) in slice.char_indices() {
                ranges.push((cursor + rel, cursor + rel + ch.len_utf8()));
            }
        }
        cursor = end;
    }
    ranges
}

fn byte_to_text_position(runs: &[BuiltRun], byte: usize, affinity: TextAffinity) -> WindowAccessibilityTextPosition {
    for (idx, run) in runs.iter().enumerate() {
        if byte < run.byte_start {
            return WindowAccessibilityTextPosition {
                node: run.id,
                character_index: 0,
            };
        }
        if byte < run.byte_end {
            let mut offset = run.byte_start;
            for (char_idx, &len) in run.character_lengths.iter().enumerate() {
                if offset >= byte {
                    return WindowAccessibilityTextPosition {
                        node: run.id,
                        character_index: char_idx,
                    };
                }
                offset += usize::from(len);
            }
            return WindowAccessibilityTextPosition {
                node: run.id,
                character_index: run.character_lengths.len(),
            };
        }
        if byte == run.byte_end {
            let is_last = idx + 1 == runs.len();
            if is_last || (!run.ends_with_newline && affinity == TextAffinity::Upstream) {
                return WindowAccessibilityTextPosition {
                    node: run.id,
                    character_index: run.character_lengths.len(),
                };
            }
        }
    }
    let last = runs.last().expect("a text field always publishes at least one run");
    WindowAccessibilityTextPosition {
        node: last.id,
        character_index: last.character_lengths.len(),
    }
}
