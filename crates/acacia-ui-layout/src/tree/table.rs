//! CSS 2.1 §17 table layout: the grid a table's box tree forms, column and
//! row sizing, border conflict resolution, and the placement of every
//! caption, row group, row, column and cell.

mod grid;
mod sizing;

use super::LayoutTree;
use super::inline::InlineLayoutDelegate;
use super::taffy_view::LayoutTreeView;
use crate::table::{
    CellAlign, CollapsedBorders, CollapsedSegment, TableBox, TableCellSlot, TableFormat, TableGeometry,
};
use acacia_ui_style::{BorderCollapse, BorderStyle, CaptionSide, TableLayout};
use grid::{Grid, build_grid};
use sizing::{Metric, cell_widths, distribute, fixed_widths, grow, grow_colspan_min};
use taffy::{
    AlignSelf, AvailableSpace, AxisStaticPosition, Baselines, BoxSizing, CompactLength, Layout, LayoutInput,
    LayoutOutput, LayoutPartialTree, Line, NodeId, OofCandidate, OofCandidates, OofPositioningArea, Point, Rect,
    RequestedAxis, ResolveOrZero, RunMode, Size, SizingMode,
};

fn no_calc(_: *const (), _: f32) -> f32 {
    0.0
}

/// What table layout keeps on a node that plays a part in a table.
pub(super) struct TableSlot {
    pub(super) part: TableBox,
    /// The border the caller styled, which the collapsing border model
    /// replaces with half of each resolved border.
    declared_border: Rect<taffy::LengthPercentage>,
    /// The top padding the caller styled, which a cell grows to place its
    /// content by `vertical-align`.
    declared_padding_top: taffy::LengthPercentage,
    /// The space a cell's top padding holds above its declared padding.
    shift: f32,
    pub(super) geometry: Option<Box<TableGeometry>>,
}

impl TableSlot {
    pub(super) fn new(part: TableBox, style: &taffy::Style) -> Self {
        Self {
            part,
            declared_border: style.border,
            declared_padding_top: style.padding.top,
            shift: 0.0,
            geometry: None,
        }
    }

    /// Takes `style` as the caller's own and drops what layout wrote into
    /// the previous one.
    pub(super) fn restyle(&mut self, style: &taffy::Style) {
        self.declared_border = style.border;
        self.declared_padding_top = style.padding.top;
        self.shift = 0.0;
    }

    /// Puts the caller's border and top padding back into `style`.
    pub(super) fn restore(&mut self, style: &mut taffy::Style) {
        style.border = self.declared_border;
        style.padding.top = self.declared_padding_top;
        self.shift = 0.0;
    }
}

/// The pixels a length names, or a percentage of `basis`.
fn length(raw: CompactLength, basis: Option<f32>) -> Option<f32> {
    match raw.tag() {
        CompactLength::LENGTH_TAG => Some(raw.value()),
        CompactLength::PERCENT_TAG => basis.map(|basis| raw.value() * basis),
        _ => None,
    }
}

fn percent(raw: CompactLength) -> Option<f32> {
    (raw.tag() == CompactLength::PERCENT_TAG).then(|| raw.value())
}

fn frame(style: &taffy::Style, basis: Option<f32>) -> Rect<f32> {
    let border = style.border.resolve_or_zero(basis, no_calc);
    let padding = style.padding.resolve_or_zero(basis, no_calc);
    Rect {
        left: border.left + padding.left,
        right: border.right + padding.right,
        top: border.top + padding.top,
        bottom: border.bottom + padding.bottom,
    }
}

fn input(run_mode: RunMode, sizing_mode: SizingMode, axis: RequestedAxis) -> LayoutInput {
    LayoutInput {
        run_mode,
        sizing_mode,
        axis,
        known_dimensions: Size::NONE,
        known_dimensions_are_definite: Size {
            width: true,
            height: true,
        },
        parent_size: Size::NONE,
        available_space: Size {
            width: AvailableSpace::MaxContent,
            height: AvailableSpace::MaxContent,
        },
        vertical_margins_are_collapsible: Line::FALSE,
    }
}

/// Writes `layout` for a table part, with the edges its style resolves to.
fn place(
    tree: &mut LayoutTree,
    node: NodeId,
    order: u32,
    location: Point<f32>,
    output: &LayoutOutput,
    basis: Option<f32>,
) {
    let style = &tree.node(node).style;
    let layout = Layout {
        order,
        location,
        size: output.size,
        scrollable_overflow_rect: output.scrollable_overflow_rect,
        scrollbar_size: Size::ZERO,
        border: style.border.resolve_or_zero(basis, no_calc),
        padding: style.padding.resolve_or_zero(basis, no_calc),
        margin: style.margin.resolve_or_zero(basis, no_calc),
    };
    tree.node_mut(node).unrounded_layout = layout;
}

/// Writes the box of a row, row group, column or column group, whose
/// content table layout places itself.
fn place_track(tree: &mut LayoutTree, node: NodeId, order: u32, rect: [f32; 4]) {
    tree.node_mut(node).unrounded_layout = Layout {
        location: Point { x: rect[0], y: rect[1] },
        size: Size {
            width: rect[2],
            height: rect[3],
        },
        ..Layout::with_order(order)
    };
}

/// Grows a cell's top padding by `shift` so its content sits where
/// `vertical-align` puts it while its border box fills its rows.
fn set_shift(tree: &mut LayoutTree, cell: NodeId, shift: f32, basis: Option<f32>) {
    let node = tree.node_mut(cell);
    let Some(slot) = node.table.as_deref_mut() else {
        return;
    };
    slot.shift = shift;
    let next = if shift > 0.0 {
        taffy::LengthPercentage::length(slot.declared_padding_top.resolve_or_zero(basis, no_calc) + shift)
    } else {
        slot.declared_padding_top
    };
    if node.style.padding.top != next {
        node.style.padding.top = next;
        node.cache.clear();
    }
}

fn shift(tree: &LayoutTree, cell: NodeId) -> f32 {
    tree.node(cell).table.as_deref().map_or(0.0, |slot| slot.shift)
}

/// One side of a box competing for a collapsed border segment.
#[derive(Clone, Copy)]
struct Candidate {
    width: f32,
    style: BorderStyle,
    /// Cell over row over row group over column over column group over
    /// table (CSS 2.1 §17.6.2.1, rule 4).
    origin: u8,
    node: NodeId,
    side: usize,
}

impl Candidate {
    fn rank(&self) -> (f32, u8, u8) {
        let style = match self.style {
            BorderStyle::Double => 4,
            BorderStyle::Solid => 3,
            BorderStyle::Dashed => 2,
            BorderStyle::Dotted => 1,
            BorderStyle::None | BorderStyle::Hidden => 0,
        };
        (self.width, style, self.origin)
    }
}

/// The candidates the four sides of `node` bring, top, right, bottom and
/// left.
fn candidates(tree: &LayoutTree, node: NodeId, origin: u8) -> [Option<Candidate>; 4] {
    let Some(slot) = tree.node(node).table.as_deref() else {
        return [None; 4];
    };
    let declared = slot.declared_border.resolve_or_zero(None, no_calc);
    let widths = [declared.top, declared.right, declared.bottom, declared.left];
    std::array::from_fn(|side| {
        Some(Candidate {
            width: widths[side],
            style: slot.part.border_styles[side],
            origin,
            node,
            side,
        })
    })
}

/// A segment while candidates compete: the best so far and whether a
/// `hidden` side suppressed it.
#[derive(Clone, Copy, Default)]
struct Contest {
    best: Option<Candidate>,
    hidden: bool,
}

impl Contest {
    /// `hidden` wins outright and `none` loses to everything; otherwise
    /// the wider border, then the stronger style, then the nearer origin
    /// wins, and a full tie keeps the earlier box, the cell further left
    /// or above.
    fn enter(&mut self, candidate: Option<Candidate>) {
        let Some(candidate) = candidate else {
            return;
        };
        match candidate.style {
            BorderStyle::Hidden => self.hidden = true,
            BorderStyle::None => {}
            _ if candidate.width <= 0.0 => {}
            _ => {
                if self.best.is_none_or(|best| candidate.rank() > best.rank()) {
                    self.best = Some(candidate);
                }
            }
        }
    }

    fn resolve(self) -> CollapsedSegment {
        match self.best {
            Some(best) if !self.hidden => CollapsedSegment {
                width: best.width,
                owner: Some((best.node, best.side)),
            },
            _ => CollapsedSegment::default(),
        }
    }
}

/// Resolves every grid line segment of the collapsing border model (CSS
/// 2.1 §17.6.2.1).
fn collapse_borders(tree: &LayoutTree, table: NodeId, grid: &Grid) -> CollapsedBorders {
    let (rows, columns) = (grid.rows.len(), grid.columns.len());
    let mut horizontal = vec![Contest::default(); (rows + 1) * columns];
    let mut vertical = vec![Contest::default(); rows * (columns + 1)];
    let mut outline =
        |sides: [Option<Candidate>; 4], row_range: std::ops::Range<usize>, column_range: std::ops::Range<usize>| {
            for column in column_range.clone() {
                horizontal[row_range.start * columns + column].enter(sides[0]);
                horizontal[row_range.end * columns + column].enter(sides[2]);
            }
            for row in row_range {
                vertical[row * (columns + 1) + column_range.start].enter(sides[3]);
                vertical[row * (columns + 1) + column_range.end].enter(sides[1]);
            }
        };
    outline(candidates(tree, table, 0), 0..rows, 0..columns);
    for column in &grid.column_boxes {
        let origin = if column.is_group { 1 } else { 2 };
        outline(
            candidates(tree, column.node, origin),
            0..rows,
            column.start..column.start + column.span,
        );
    }
    for group in &grid.groups {
        if let Some(node) = group.node {
            outline(candidates(tree, node, 3), group.rows.clone(), 0..columns);
        }
    }
    for (index, row) in grid.rows.iter().enumerate() {
        if let Some(node) = row.node {
            outline(candidates(tree, node, 4), index..index + 1, 0..columns);
        }
    }
    for cell in grid.cells.iter().filter(|cell| !cell.anonymous) {
        let range = cell.column..cell.column + cell.columns;
        outline(candidates(tree, cell.node, 5), cell.row..cell.row + cell.rows, range);
    }
    CollapsedBorders {
        rows,
        columns,
        horizontal: horizontal.into_iter().map(Contest::resolve).collect(),
        vertical: vertical.into_iter().map(Contest::resolve).collect(),
    }
}

/// Half of the widest segment along each side of `rows` by `columns`:
/// the part of a collapsed border that lies inside that box.
fn half_borders(
    borders: &CollapsedBorders,
    rows: std::ops::Range<usize>,
    columns: std::ops::Range<usize>,
) -> Rect<f32> {
    let widest = |iter: &mut dyn Iterator<Item = f32>| iter.fold(0.0_f32, f32::max) / 2.0;
    Rect {
        top: widest(&mut columns.clone().map(|c| borders.horizontal(rows.start, c).width)),
        bottom: widest(&mut columns.clone().map(|c| borders.horizontal(rows.end, c).width)),
        left: widest(&mut rows.clone().map(|r| borders.vertical(r, columns.start).width)),
        right: widest(&mut rows.map(|r| borders.vertical(r, columns.end).width)),
    }
}

fn apply_cell_borders(tree: &mut LayoutTree, grid: &Grid, borders: &CollapsedBorders) {
    for cell in grid.cells.iter().filter(|cell| !cell.anonymous) {
        let half = half_borders(
            borders,
            cell.row..cell.row + cell.rows,
            cell.column..cell.column + cell.columns,
        );
        let next = Rect {
            top: taffy::LengthPercentage::length(half.top),
            right: taffy::LengthPercentage::length(half.right),
            bottom: taffy::LengthPercentage::length(half.bottom),
            left: taffy::LengthPercentage::length(half.left),
        };
        let node = tree.node_mut(cell.node);
        if node.style.border != next {
            node.style.border = next;
            node.cache.clear();
        }
    }
}

/// The space `widths[range]` take with the spacing between the visible
/// ones.
fn span(widths: &[f32], visible: &[bool], range: std::ops::Range<usize>, spacing: f32) -> f32 {
    let shown = range.clone().filter(|&index| visible[index]).count();
    let sum: f32 = range.filter(|&index| visible[index]).map(|index| widths[index]).sum();
    sum + spacing * shown.saturating_sub(1) as f32
}

/// Lays out a table and everything in it (CSS 2.1 §17.4-§17.6).
pub(super) fn compute_table_layout<D>(
    view: &mut LayoutTreeView<'_, D>,
    table: NodeId,
    inputs: LayoutInput,
    format: TableFormat,
) -> LayoutOutput
where
    D: InlineLayoutDelegate + ?Sized,
{
    let grid = build_grid(view.tree, table);
    let (row_count, column_count) = (grid.rows.len(), grid.columns.len());
    let collapse = format.border_collapse == BorderCollapse::Collapse;
    let spacing = if collapse { [0.0, 0.0] } else { format.border_spacing };
    let parent_width = inputs.parent_size.width;
    let borders = collapse.then(|| collapse_borders(view.tree, table, &grid));
    let table_frame = match &borders {
        Some(borders) => {
            apply_cell_borders(view.tree, &grid, borders);
            if column_count == 0 || row_count == 0 {
                Rect::ZERO
            } else {
                half_borders(borders, 0..row_count, 0..column_count)
            }
        }
        None => frame(&view.tree.node(table).style, parent_width),
    };
    let frame_x = table_frame.left + table_frame.right;
    let frame_y = table_frame.top + table_frame.bottom;
    let shown_columns: Vec<bool> = grid.columns.iter().map(|column| !column.collapse).collect();
    let shown_rows: Vec<bool> = grid.rows.iter().map(|row| !row.collapse).collect();
    let gaps = |count: usize, spacing: f32| if count > 0 { spacing * (count + 1) as f32 } else { 0.0 };
    let spacing_x = gaps(shown_columns.iter().filter(|&&shown| shown).count(), spacing[0]);

    let style = &view.tree.node(table).style;
    let adjust = if style.box_sizing == BoxSizing::ContentBox {
        Size {
            width: frame_x,
            height: frame_y,
        }
    } else {
        Size::ZERO
    };
    let inherent = inputs.sizing_mode == SizingMode::InherentSize;
    let aspect_ratio = style.aspect_ratio.filter(|ratio| *ratio > 0.0);
    let mut style_width = inherent
        .then(|| length(style.size.width.into_raw(), parent_width))
        .flatten()
        .map(|w| w + adjust.width);
    let style_height = inherent
        .then(|| length(style.size.height.into_raw(), inputs.parent_size.height))
        .flatten()
        .map(|h| h + adjust.height);
    let mut min_width = length(style.min_size.width.into_raw(), parent_width).map(|w| w + adjust.width);
    let max_width = length(style.max_size.width.into_raw(), parent_width).map(|w| w + adjust.width);
    let min_height = length(style.min_size.height.into_raw(), inputs.parent_size.height).map(|h| h + adjust.height);
    if let Some(ratio) = aspect_ratio {
        if let Some(min_h) = min_height {
            let transferred = ((min_h - adjust.height).max(0.0) * ratio) + adjust.width;
            min_width = Some(min_width.map_or(transferred, |w| w.max(transferred)));
        }
        if style_width.is_none()
            && let Some(height) = style_height
        {
            style_width = Some(((height - adjust.height).max(0.0) * ratio) + adjust.width);
        }
    }
    let fixed_layout = format.layout == TableLayout::Fixed && style_width.is_some();

    let caption_min = grid
        .captions
        .iter()
        .map(|&(caption, _)| {
            let mut probe = input(
                RunMode::ComputeSize,
                SizingMode::InherentSize,
                RequestedAxis::Horizontal,
            );
            probe.available_space.width = AvailableSpace::MinContent;
            let margin = view.tree.node(caption).style.margin.resolve_or_zero(None, no_calc);
            view.compute_child_layout(caption, probe).size.width + margin.left + margin.right
        })
        .fold(0.0_f32, f32::max);

    let clamp = |width: f32| {
        let width = max_width.map_or(width, |max| width.min(max));
        min_width.map_or(width, |min| width.max(min))
    };
    let (mut widths, mut table_width) = if fixed_layout {
        let target = clamp(inputs.known_dimensions.width.or(style_width).unwrap_or(0.0)).max(caption_min);
        let inner = (target - frame_x - spacing_x).max(0.0);
        let widths = fixed_widths(view.tree, &grid, inner, spacing[0]);
        let sum: f32 = widths.iter().sum();
        (widths, target.max(sum + frame_x + spacing_x))
    } else {
        let metrics = column_metrics(view, &grid, spacing[0]);
        let grid_min = metrics.iter().map(|m| m.min).sum::<f32>() + frame_x + spacing_x;
        let grid_max = metrics.iter().map(|m| m.max).sum::<f32>() + frame_x + spacing_x;
        let width = match (inputs.known_dimensions.width, style_width) {
            (Some(width), _) => width,
            (None, Some(width)) => clamp(width),
            (None, None) => clamp(match inputs.available_space.width {
                AvailableSpace::Definite(available) => available.min(grid_max),
                AvailableSpace::MinContent => grid_min,
                AvailableSpace::MaxContent => grid_max,
            }),
        };
        let width = width.max(grid_min).max(caption_min);
        (distribute(&metrics, (width - frame_x - spacing_x).max(0.0)), width)
    };
    for (column, shown) in shown_columns.iter().enumerate() {
        if !shown {
            table_width -= widths[column];
            widths[column] = 0.0;
        }
    }

    if inputs.run_mode == RunMode::ComputeSize && inputs.axis == RequestedAxis::Horizontal {
        return LayoutOutput::from_outer_size(Size {
            width: table_width,
            height: 0.0,
        });
    }

    let row_width = Some(span(&widths, &shown_columns, 0..column_count, spacing[0]));
    let shown_row_count = shown_rows.iter().filter(|&&shown| shown).count();
    let table_inner_height = inputs
        .known_dimensions
        .height
        .or(style_height)
        .map(|h| (h - frame_y - gaps(shown_row_count, spacing[1])).max(0.0));
    let mut column_x = vec![0.0; column_count];
    let mut x = table_frame.left + if column_count > 0 { spacing[0] } else { 0.0 };
    for column in 0..column_count {
        column_x[column] = x;
        if shown_columns[column] {
            x += widths[column] + spacing[0];
        }
    }

    // Row heights: the rows' own heights, single-row cells, baselines, then
    // the cells spanning rows (CSS 2.1 §17.5.3).
    let mut heights: Vec<f32> = grid
        .rows
        .iter()
        .map(|row| {
            row.node
                .and_then(|node| length(view.tree.node(node).style.size.height.into_raw(), None))
                .unwrap_or(0.0)
        })
        .collect();
    let mut ascent: Vec<Option<f32>> = vec![None; row_count];
    let mut descent = vec![0.0_f32; row_count];
    let mut natural = Vec::with_capacity(grid.cells.len());
    for cell in &grid.cells {
        let width = span(
            &widths,
            &shown_columns,
            cell.column..cell.column + cell.columns,
            spacing[0],
        );
        let lift = shift(view.tree, cell.node);
        let sizing = if cell.anonymous {
            SizingMode::InherentSize
        } else {
            SizingMode::ContentSize
        };
        let mut probe = input(RunMode::ComputeSize, sizing, RequestedAxis::Vertical);
        probe.known_dimensions.width = Some(width);
        probe.parent_size.width = row_width;
        if cell.anonymous {
            probe.parent_size.height = table_inner_height;
        }
        probe.available_space.width = AvailableSpace::Definite(width);
        let style = &view.tree.node(cell.node).style;
        let styled = (!cell.anonymous)
            .then(|| length(style.size.height.into_raw(), None))
            .flatten()
            .map(|height| {
                height
                    + if style.box_sizing == BoxSizing::ContentBox {
                        frame(style, row_width).top + frame(style, row_width).bottom
                    } else {
                        0.0
                    }
            });
        let height = (view.compute_child_layout(cell.node, probe).size.height - lift).max(styled.unwrap_or(0.0));
        let baseline = if cell.align == CellAlign::Baseline && !cell.anonymous {
            let mut probe = input(RunMode::PerformLayout, SizingMode::InherentSize, RequestedAxis::Both);
            probe.known_dimensions.width = Some(width);
            probe.parent_size.width = row_width;
            probe.available_space.width = AvailableSpace::Definite(width);
            view.compute_child_layout(cell.node, probe)
                .baselines
                .first
                .map(|baseline| baseline - lift)
        } else {
            None
        };
        if cell.rows == 1 {
            heights[cell.row] = heights[cell.row].max(height);
            if let Some(baseline) = baseline {
                ascent[cell.row] = Some(ascent[cell.row].map_or(baseline, |a| a.max(baseline)));
                descent[cell.row] = descent[cell.row].max(height - baseline);
            }
        }
        natural.push((height, baseline));
    }
    for row in 0..row_count {
        if let Some(ascent) = ascent[row] {
            heights[row] = heights[row].max(ascent + descent[row]);
        }
    }
    let mut spanning: Vec<usize> = (0..grid.cells.len())
        .filter(|&index| grid.cells[index].rows > 1)
        .collect();
    spanning.sort_by_key(|&index| grid.cells[index].rows);
    for index in spanning {
        let cell = &grid.cells[index];
        let range = cell.row..cell.row + cell.rows;
        let mut tracks: Vec<Metric> = heights[range.clone()]
            .iter()
            .map(|&height| Metric {
                min: height,
                max: height,
                ..Metric::default()
            })
            .collect();
        grow(
            &mut tracks,
            natural[index].0 - spacing[1] * (cell.rows - 1) as f32,
            |metric| &mut metric.min,
        );
        for (height, track) in heights[range].iter_mut().zip(tracks) {
            *height = track.min;
        }
    }
    for (height, shown) in heights.iter_mut().zip(&shown_rows) {
        if !shown {
            *height = 0.0;
        }
    }

    let mut caption_boxes = Vec::with_capacity(grid.captions.len());
    for &(caption, side) in &grid.captions {
        let margin = view
            .tree
            .node(caption)
            .style
            .margin
            .resolve_or_zero(Some(table_width), no_calc);
        let width = (table_width - margin.left - margin.right).max(0.0);
        let mut probe = input(RunMode::ComputeSize, SizingMode::InherentSize, RequestedAxis::Vertical);
        probe.known_dimensions.width = Some(width);
        probe.parent_size.width = Some(table_width);
        probe.available_space.width = AvailableSpace::Definite(width);
        let height = view.compute_child_layout(caption, probe).size.height;
        caption_boxes.push((caption, side, margin, width, height));
    }
    let captions_height = |wanted: CaptionSide| -> f32 {
        caption_boxes
            .iter()
            .filter(|(_, side, ..)| *side == wanted)
            .map(|(_, _, margin, _, height)| height + margin.top + margin.bottom)
            .sum()
    };
    let (top_height, bottom_height) = (captions_height(CaptionSide::Top), captions_height(CaptionSide::Bottom));

    let effective_rows = if column_count > 0 { shown_row_count } else { 0 };
    let content_height = frame_y + heights.iter().sum::<f32>() + gaps(effective_rows, spacing[1]);
    let ratio_height = aspect_ratio.map(|ratio| ((table_width - adjust.width).max(0.0) / ratio) + adjust.height);
    let wanted = inputs
        .known_dimensions
        .height
        .map(|height| height - top_height - bottom_height)
        .or(style_height)
        .or(ratio_height)
        .map(|height| min_height.map_or(height, |min| height.max(min)))
        .or(min_height);
    let grid_height = match wanted {
        Some(wanted) if wanted > content_height && shown_row_count > 0 => {
            let mut tracks: Vec<Metric> = heights
                .iter()
                .zip(&shown_rows)
                .filter(|(_, shown)| **shown)
                .map(|(&height, _)| Metric {
                    min: height,
                    max: height,
                    ..Metric::default()
                })
                .collect();
            let total = tracks.iter().map(|track| track.min).sum::<f32>() + wanted - content_height;
            grow(&mut tracks, total, |metric| &mut metric.min);
            let mut tracks = tracks.into_iter();
            for (height, shown) in heights.iter_mut().zip(&shown_rows) {
                if *shown && let Some(track) = tracks.next() {
                    *height = track.min;
                }
            }
            wanted
        }
        Some(wanted) => wanted.max(content_height),
        None => content_height,
    };
    let size = Size {
        width: table_width,
        height: top_height + grid_height + bottom_height,
    };
    if inputs.run_mode == RunMode::ComputeSize {
        return LayoutOutput::from_outer_size(size);
    }

    let grid_y = top_height;
    let mut row_y = vec![0.0; row_count];
    let mut y = grid_y + table_frame.top + if row_count > 0 { spacing[1] } else { 0.0 };
    for row in 0..row_count {
        row_y[row] = y;
        if shown_rows[row] {
            y += heights[row] + spacing[1];
        }
    }
    let columns_start = column_x.first().copied().unwrap_or(table_frame.left);
    let columns_width = span(&widths, &shown_columns, 0..column_count, spacing[0]);
    let mut order = 0;
    let mut next_order = || {
        order += 1;
        order - 1
    };

    let mut group_origin = vec![Point::ZERO; grid.groups.len()];
    for (index, group) in grid.groups.iter().enumerate() {
        let top = row_y.get(group.rows.start).copied().unwrap_or(y);
        let bottom = if group.rows.is_empty() {
            top
        } else {
            row_y[group.rows.end - 1] + heights[group.rows.end - 1]
        };
        group_origin[index] = Point {
            x: columns_start,
            y: top,
        };
        if let Some(node) = group.node {
            place_track(
                view.tree,
                node,
                next_order(),
                [columns_start, top, columns_width, bottom - top],
            );
        }
    }
    let mut row_origin = vec![Point::ZERO; row_count];
    for (index, row) in grid.rows.iter().enumerate() {
        row_origin[index] = Point {
            x: columns_start,
            y: row_y[index],
        };
        if let Some(node) = row.node {
            let parent = if Some(row.parent) == grid.groups[row.group].node {
                group_origin[row.group]
            } else {
                Point::ZERO
            };
            let rect = [
                columns_start - parent.x,
                row_y[index] - parent.y,
                columns_width,
                heights[index],
            ];
            place_track(view.tree, node, next_order(), rect);
        }
    }
    let rows_height = row_count
        .checked_sub(1)
        .map_or(0.0, |last| row_y[last] + heights[last] - row_y[0]);
    let rows_top = row_y.first().copied().unwrap_or(y);
    for column in &grid.column_boxes {
        let width = span(
            &widths,
            &shown_columns,
            column.start..column.start + column.span,
            spacing[0],
        );
        let x = column_x.get(column.start).copied().unwrap_or(columns_start);
        let parent = grid
            .column_boxes
            .iter()
            .find(|outer| outer.node == column.parent)
            .map_or(Point::ZERO, |outer| Point {
                x: column_x.get(outer.start).copied().unwrap_or(columns_start),
                y: rows_top,
            });
        place_track(
            view.tree,
            column.node,
            next_order(),
            [x - parent.x, rows_top - parent.y, width, rows_height],
        );
    }

    let mut candidates = OofCandidates::new();
    let mut slots = Vec::with_capacity(grid.cells.len());
    for (index, cell) in grid.cells.iter().enumerate() {
        if !shown_rows[cell.row] || !shown_columns[cell.column] {
            view.compute_child_layout(cell.node, LayoutInput::HIDDEN);
            continue;
        }
        let width = span(
            &widths,
            &shown_columns,
            cell.column..cell.column + cell.columns,
            spacing[0],
        );
        let height = span(&heights, &shown_rows, cell.row..cell.row + cell.rows, spacing[1]);
        let (content, baseline) = natural[index];
        let lift = match cell.align {
            CellAlign::Top => 0.0,
            CellAlign::Middle => (height - content) / 2.0,
            CellAlign::Bottom => height - content,
            CellAlign::Baseline => match (ascent[cell.row], baseline) {
                (Some(ascent), Some(baseline)) => ascent - baseline,
                _ => 0.0,
            },
        }
        .max(0.0);
        if !cell.anonymous {
            set_shift(view.tree, cell.node, lift, row_width);
        }
        let mut perform = input(RunMode::PerformLayout, SizingMode::InherentSize, RequestedAxis::Both);
        perform.known_dimensions = Size {
            width: Some(width),
            height: (!cell.anonymous).then_some(height),
        };
        perform.known_dimensions_are_definite.height = cell.anonymous
            || table_inner_height.is_some()
            || length(
                view.tree.node(cell.node).style.size.height.into_raw(),
                table_inner_height,
            )
            .is_some();
        perform.parent_size.width = row_width;
        if cell.anonymous {
            perform.parent_size.height = Some(height);
        }
        perform.available_space = Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::Definite(height),
        };
        let mut output = view.compute_child_layout(cell.node, perform);
        if !cell.anonymous {
            output.size = Size { width, height };
        }
        let at = Point {
            x: column_x[cell.column],
            y: row_y[cell.row],
        };
        let parent = if grid.rows[cell.row].node == Some(cell.parent) {
            row_origin[cell.row]
        } else if grid.groups[grid.rows[cell.row].group].node == Some(cell.parent) {
            group_origin[grid.rows[cell.row].group]
        } else {
            Point::ZERO
        };
        let location = Point {
            x: at.x - parent.x,
            y: at.y - parent.y,
        };
        place(view.tree, cell.node, next_order(), location, &output, row_width);
        output.oof_candidates.translate(at);
        candidates.append(&mut output.oof_candidates);
        slots.push(TableCellSlot {
            node: cell.node,
            row: cell.row as u32,
            column: cell.column as u32,
            rows: cell.rows as u32,
            columns: cell.columns as u32,
        });
    }

    let mut top_cursor = 0.0;
    let mut bottom_cursor = grid_y + grid_height;
    for (caption, side, margin, width, height) in caption_boxes {
        let mut perform = input(RunMode::PerformLayout, SizingMode::InherentSize, RequestedAxis::Both);
        perform.known_dimensions = Size {
            width: Some(width),
            height: Some(height),
        };
        perform.parent_size.width = Some(table_width);
        perform.available_space = Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::Definite(height),
        };
        let mut output = view.compute_child_layout(caption, perform);
        let cursor = if side == CaptionSide::Top {
            &mut top_cursor
        } else {
            &mut bottom_cursor
        };
        let at = Point {
            x: margin.left,
            y: *cursor + margin.top,
        };
        *cursor += height + margin.top + margin.bottom;
        place(view.tree, caption, next_order(), at, &output, Some(table_width));
        output.oof_candidates.translate(at);
        candidates.append(&mut output.oof_candidates);
    }
    for &node in &grid.hidden {
        view.compute_child_layout(node, LayoutInput::HIDDEN);
    }
    let table_border = view
        .tree
        .node(table)
        .style
        .border
        .resolve_or_zero(parent_width, no_calc);
    for &node in &grid.out_of_flow {
        let area = |start: f32, end: f32| {
            AxisStaticPosition::from_alignment(
                AlignSelf::START,
                Line {
                    start,
                    end: end.max(start),
                },
                false,
            )
        };
        candidates.push(OofCandidate {
            node,
            order: next_order(),
            position: view.tree.node(node).style.position,
            static_position: Point {
                x: area(table_frame.left, table_width - table_frame.right),
                y: area(grid_y + table_frame.top, grid_y + grid_height - table_frame.bottom),
            },
        });
    }

    let baseline = if row_count == 0 {
        None
    } else if let Some(first_ascent) = ascent[0] {
        Some(row_y[0] + first_ascent)
    } else {
        let mut fallback: Option<f32> = None;
        for cell in grid.cells.iter().filter(|cell| cell.row == 0 && !cell.anonymous) {
            let bottom_edge = frame(&view.tree.node(cell.node).style, row_width).bottom;
            let content_bottom = (row_y[0] + heights[0] - bottom_edge).max(row_y[0]);
            fallback = Some(fallback.map_or(content_bottom, |best| best.max(content_bottom)));
        }
        Some(fallback.unwrap_or(row_y[0]))
    };
    view.tree
        .node_mut(table)
        .table
        .as_deref_mut()
        .expect("a table keeps its table slot")
        .geometry = Some(Box::new(TableGeometry {
        grid: [0.0, grid_y, table_width, grid_height],
        columns: column_x.iter().zip(&widths).map(|(&x, &width)| [x, width]).collect(),
        rows: row_y.iter().zip(&heights).map(|(&y, &height)| [y, height]).collect(),
        row_nodes: grid.rows.iter().map(|row| row.node).collect(),
        cells: slots,
        collapsed_borders: borders,
    }));
    LayoutOutput {
        size,
        scrollable_overflow_rect: Rect {
            left: 0.0,
            top: 0.0,
            right: size.width,
            bottom: size.height,
        },
        baselines: Baselines::from_first(baseline),
        oof_candidates: candidates,
        oof_positioning_area: Some(OofPositioningArea {
            size: Size {
                width: (size.width - table_border.left - table_border.right).max(0.0),
                height: (size.height - table_border.top - table_border.bottom).max(0.0),
            },
            offset: Point {
                x: table_border.left,
                y: table_border.top,
            },
        }),
        ..LayoutOutput::HIDDEN
    }
}

/// Each column's minimum and maximum width, percentage and whether a
/// length fixes it, from the columns and then the cells, narrowest span
/// first (CSS 2.1 §17.5.2.2).
fn column_metrics<D>(view: &mut LayoutTreeView<'_, D>, grid: &Grid, spacing: f32) -> Vec<Metric>
where
    D: InlineLayoutDelegate + ?Sized,
{
    let mut metrics: Vec<Metric> = grid
        .columns
        .iter()
        .map(|column| {
            let fixed = length(column.width.into_raw(), None).filter(|_| percent(column.width.into_raw()).is_none());
            Metric {
                min: 0.0,
                max: fixed.unwrap_or(0.0),
                percent: percent(column.width.into_raw()),
                fixed: fixed.is_some(),
            }
        })
        .collect();
    let mut spanning = Vec::new();
    for cell in &grid.cells {
        let widths = cell_widths(view, cell.node, cell.anonymous);
        if cell.columns == 1 {
            let metric = &mut metrics[cell.column];
            metric.min = metric.min.max(widths.min);
            metric.max = metric.max.max(widths.max);
            metric.fixed |= widths.fixed;
            if let Some(cell_percent) = widths.percent {
                metric.percent = Some(metric.percent.map_or(cell_percent, |p| p.max(cell_percent)));
            }
        } else {
            spanning.push((cell.column..cell.column + cell.columns, widths));
        }
    }
    spanning.sort_by_key(|(range, _)| range.len());
    for (range, widths) in spanning {
        let gaps = spacing * (range.len() - 1) as f32;
        grow_colspan_min(&mut metrics[range.clone()], widths.min - gaps);
        grow(&mut metrics[range], widths.max - gaps, |metric| &mut metric.max);
    }
    for metric in &mut metrics {
        metric.max = metric.max.max(metric.min);
    }
    metrics
}
