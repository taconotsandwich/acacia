use std::collections::HashMap;

use acacia_core::Rect;
use acacia_ui_layout::computed_to_taffy_for_element;
use acacia_ui_style::{Display, LengthPercentageAuto, Position};
use taffy::prelude::{FromLength, FromPercent, TaffyAuto, TaffyGridLine};

use crate::MountedUiInstance;
use crate::systems::layout::replaced::is_replaced_node;

#[derive(Clone, Copy)]
enum ColWidth {
    Px(f32),
    Percent(f32),
}

struct StaticTableCell {
    cell_idx: u32,
    row_node: u32,
    row_start: usize,
    row_span: usize,
    col_start: usize,
    col_span: usize,
}

struct StaticTablePlan {
    table_idx: u32,
    col_widths: Vec<Option<ColWidth>>,
    groups: Vec<(Option<u32>, Vec<u32>)>,
    rows: Vec<u32>,
    cells: Vec<StaticTableCell>,
    num_cols: usize,
    num_rows: usize,
}

pub(super) fn prepare(state: &mut MountedUiInstance) {
    let plans = collect_plans(state);
    for plan in plans {
        apply_plan(state, &plan);
    }
}

pub(super) fn sync_wrappers(state: &mut MountedUiInstance) {
    let plans = collect_plans(state);
    for plan in plans {
        sync_plan_wrappers(state, &plan);
    }
}

fn collect_plans(state: &MountedUiInstance) -> Vec<StaticTablePlan> {
    let mut plans = Vec::new();
    for index in 0..state.node_count() as u32 {
        if let Some(plan) = collect_table(state, index) {
            plans.push(plan);
        }
    }
    plans
}

fn collect_table(state: &MountedUiInstance, table_idx: u32) -> Option<StaticTablePlan> {
    state.nodes[table_idx as usize].taffy_node?;
    if !state.view().node(table_idx).is_element()
        || !state.view().is_displayed(table_idx)
        || !matches!(
            state.nodes[table_idx as usize].computed_style.display,
            Display::Table | Display::InlineTable
        )
        || state.tables.iter().any(|table| table.view == table_idx)
    {
        return None;
    }

    let ordered_children = state
        .visual_order
        .children(table_idx, &state.dom.nodes[table_idx as usize].children)
        .to_vec();
    let col_widths = read_colgroup_widths(state, &ordered_children);
    let groups = collect_groups(state, &ordered_children);
    if groups.is_empty() {
        return None;
    }

    let mut occupied: Vec<Vec<bool>> = Vec::new();
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    let mut num_cols = col_widths.len();
    let mut cur_row = 0usize;

    for (_, group_rows) in &groups {
        let group_len = group_rows.len();
        for (local_idx, &row_node) in group_rows.iter().enumerate() {
            let remaining = group_len - local_idx;
            while occupied.len() <= cur_row {
                occupied.push(Vec::new());
            }
            rows.push(row_node);
            let row_cells = collect_row_cells(state, row_node);
            let mut col_cursor = 0usize;
            for cell_idx in row_cells {
                let colspan = parse_colspan(state, cell_idx);
                let rowspan = parse_rowspan(state, cell_idx, remaining);
                while occupied[cur_row].get(col_cursor).copied().unwrap_or(false) {
                    col_cursor += 1;
                }
                mark_occupied(&mut occupied, cur_row, rowspan, col_cursor, colspan);
                num_cols = num_cols.max(col_cursor + colspan);
                cells.push(StaticTableCell {
                    cell_idx,
                    row_node,
                    row_start: cur_row,
                    row_span: rowspan,
                    col_start: col_cursor,
                    col_span: colspan,
                });
                col_cursor += colspan;
            }
            cur_row += 1;
        }
    }

    if cells.is_empty() || num_cols == 0 {
        return None;
    }

    Some(StaticTablePlan {
        table_idx,
        col_widths,
        groups,
        rows,
        cells,
        num_cols,
        num_rows: cur_row.max(occupied.len()),
    })
}

fn read_colgroup_widths(state: &MountedUiInstance, children: &[u32]) -> Vec<Option<ColWidth>> {
    let mut widths = Vec::new();
    for &child in children {
        let tag = state.dom.nodes[child as usize].tag.as_str();
        if tag == "col" {
            widths.push(col_width(state, child));
        } else if tag == "colgroup" {
            for &col in &state.dom.nodes[child as usize].children {
                if state.dom.nodes[col as usize].tag == "col" {
                    widths.push(col_width(state, col));
                }
            }
        }
    }
    widths
}

fn col_width(state: &MountedUiInstance, node: u32) -> Option<ColWidth> {
    match state.nodes[node as usize].computed_style.width {
        LengthPercentageAuto::Px(w) if w.is_finite() && w >= 0.0 => Some(ColWidth::Px(w)),
        LengthPercentageAuto::Percent(p) if p.is_finite() && p >= 0.0 => Some(ColWidth::Percent(p)),
        _ => None,
    }
}

fn collect_groups(state: &MountedUiInstance, children: &[u32]) -> Vec<(Option<u32>, Vec<u32>)> {
    let mut head = Vec::new();
    let mut body = Vec::new();
    let mut foot = Vec::new();
    let mut loose_rows = Vec::new();

    let flush_loose = |loose: &mut Vec<u32>, dest: &mut Vec<(Option<u32>, Vec<u32>)>| {
        if !loose.is_empty() {
            dest.push((None, std::mem::take(loose)));
        }
    };

    for &child in children {
        if !state.view().node(child).is_element() {
            continue;
        }
        let style = &state.nodes[child as usize].computed_style;
        if style.display == Display::None || matches!(style.position, Position::Absolute | Position::Fixed) {
            continue;
        }
        match style.display {
            Display::TableHeaderGroup => {
                let rows = collect_section_rows(state, child);
                if !rows.is_empty() {
                    head.push((Some(child), rows));
                }
            }
            Display::TableRowGroup => {
                flush_loose(&mut loose_rows, &mut body);
                let rows = collect_section_rows(state, child);
                if !rows.is_empty() {
                    body.push((Some(child), rows));
                }
            }
            Display::TableFooterGroup => {
                let rows = collect_section_rows(state, child);
                if !rows.is_empty() {
                    foot.push((Some(child), rows));
                }
            }
            Display::TableRow => loose_rows.push(child),
            _ => {}
        }
    }
    flush_loose(&mut loose_rows, &mut body);
    head.extend(body);
    head.extend(foot);
    head
}

fn collect_section_rows(state: &MountedUiInstance, section: u32) -> Vec<u32> {
    state
        .visual_order
        .children(section, &state.dom.nodes[section as usize].children)
        .iter()
        .copied()
        .filter(|&child| {
            let style = &state.nodes[child as usize].computed_style;
            state.view().node(child).is_element()
                && style.display != Display::None
                && !matches!(style.position, Position::Absolute | Position::Fixed)
                && (style.display == Display::TableRow || state.dom.nodes[child as usize].tag == "tr")
        })
        .collect()
}

fn collect_row_cells(state: &MountedUiInstance, row: u32) -> Vec<u32> {
    state
        .visual_order
        .children(row, &state.dom.nodes[row as usize].children)
        .iter()
        .copied()
        .filter(|&child| {
            let style = &state.nodes[child as usize].computed_style;
            state.view().node(child).is_element()
                && style.display != Display::None
                && !matches!(style.position, Position::Absolute | Position::Fixed)
                && (style.display == Display::TableCell
                    || matches!(state.dom.nodes[child as usize].tag.as_str(), "th" | "td"))
        })
        .collect()
}

fn parse_colspan(state: &MountedUiInstance, cell: u32) -> usize {
    state
        .view()
        .value(cell, "colspan")
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|&span| span >= 1)
        .unwrap_or(1)
        .min(1000)
}

fn parse_rowspan(state: &MountedUiInstance, cell: u32, remaining_in_group: usize) -> usize {
    match state
        .view()
        .value(cell, "rowspan")
        .and_then(|value| value.trim().parse::<usize>().ok())
    {
        Some(0) => remaining_in_group.max(1),
        Some(span) => span.clamp(1, remaining_in_group.max(1)),
        None => 1,
    }
}

fn mark_occupied(occupied: &mut Vec<Vec<bool>>, row_start: usize, row_span: usize, col_start: usize, col_span: usize) {
    while occupied.len() < row_start + row_span {
        occupied.push(Vec::new());
    }
    for row in &mut occupied[row_start..row_start + row_span] {
        if row.len() < col_start + col_span {
            row.resize(col_start + col_span, false);
        }
        for slot in &mut row[col_start..col_start + col_span] {
            *slot = true;
        }
    }
}

fn apply_plan(state: &mut MountedUiInstance, plan: &StaticTablePlan) {
    let Some(table_taffy) = state.nodes[plan.table_idx as usize].taffy_node else {
        return;
    };

    for (group_node, group_rows) in &plan.groups {
        if let Some(group) = group_node
            && let Some(taffy) = state.nodes[*group as usize].taffy_node
        {
            state.layout_tree.set_children(taffy, &[]);
        }
        for &row in group_rows {
            if let Some(taffy) = state.nodes[row as usize].taffy_node {
                state.layout_tree.set_children(taffy, &[]);
            }
        }
    }

    let col_tracks: Vec<taffy::GridTemplateComponent<String>> = (0..plan.num_cols)
        .map(|col| {
            let track = match plan.col_widths.get(col).and_then(|width| *width) {
                Some(ColWidth::Px(px)) => taffy::TrackSizingFunction::from_length(px),
                Some(ColWidth::Percent(pct)) => taffy::TrackSizingFunction::from_percent(pct / 100.0),
                None => {
                    let has_fixed_cell = plan.cells.iter().any(|cell| {
                        cell.col_span == 1
                            && cell.col_start == col
                            && matches!(
                                state.nodes[cell.cell_idx as usize].computed_style.width,
                                LengthPercentageAuto::Px(_)
                            )
                    });
                    if has_fixed_cell {
                        taffy::TrackSizingFunction {
                            min: taffy::MinTrackSizingFunction::auto(),
                            max: taffy::MaxTrackSizingFunction::max_content(),
                        }
                    } else {
                        taffy::TrackSizingFunction::AUTO
                    }
                }
            };
            taffy::GridTemplateComponent::Single(track)
        })
        .collect();

    let row_tracks: Vec<taffy::GridTemplateComponent<String>> = (0..plan.num_rows)
        .map(|row_idx| {
            let track = plan
                .rows
                .get(row_idx)
                .and_then(|&row_node| match state.nodes[row_node as usize].computed_style.height {
                    LengthPercentageAuto::Px(h) if h.is_finite() && h >= 0.0 => Some(taffy::TrackSizingFunction {
                        min: taffy::MinTrackSizingFunction::length(h),
                        max: taffy::MaxTrackSizingFunction::auto(),
                    }),
                    _ => None,
                })
                .unwrap_or(taffy::TrackSizingFunction::AUTO);
            taffy::GridTemplateComponent::Single(track)
        })
        .collect();

    let mut table_style = computed_to_taffy_for_element(&state.nodes[plan.table_idx as usize].computed_style, false);
    table_style.display = taffy::Display::Grid;
    table_style.justify_content = taffy::JustifyContent::NORMAL;
    table_style.align_content = taffy::AlignContent::NORMAL;
    table_style.grid_template_columns = col_tracks;
    table_style.grid_template_rows = row_tracks;
    table_style.grid_auto_flow = taffy::GridAutoFlow::Row;
    state.layout_tree.set_style(table_taffy, table_style);

    let mut children = Vec::with_capacity(plan.cells.len());
    for cell in &plan.cells {
        let Some(cell_taffy) = state.nodes[cell.cell_idx as usize].taffy_node else {
            continue;
        };
        let is_replaced = is_replaced_node(state.view(), cell.cell_idx);
        let mut style = computed_to_taffy_for_element(&state.nodes[cell.cell_idx as usize].computed_style, is_replaced);
        style.grid_row = taffy::Line {
            start: taffy::GridPlacement::from_line_index(cell.row_start as i16 + 1),
            end: taffy::GridPlacement::Span(cell.row_span as u16),
        };
        style.grid_column = taffy::Line {
            start: taffy::GridPlacement::from_line_index(cell.col_start as i16 + 1),
            end: taffy::GridPlacement::Span(cell.col_span as u16),
        };
        state.layout_tree.set_style(cell_taffy, style);
        children.push(cell_taffy);
    }
    state.generated.bracket(plan.table_idx, &mut children);
    state.layout_tree.set_children(table_taffy, &children);
}

fn sync_plan_wrappers(state: &mut MountedUiInstance, plan: &StaticTablePlan) {
    let Some(table_taffy) = state.nodes[plan.table_idx as usize].taffy_node else {
        return;
    };
    let (content_x, content_y) = state.layout_tree.content_origin(table_taffy);
    let (content_w, _) = state.layout_tree.content_box(table_taffy);

    let mut row_bounds: HashMap<u32, (f32, f32)> = HashMap::new();
    for cell in &plan.cells {
        if cell.row_span != 1 {
            continue;
        }
        let Some(cell_taffy) = state.nodes[cell.cell_idx as usize].taffy_node else {
            continue;
        };
        let rect = state.layout_tree.layout(cell_taffy);
        let entry = row_bounds
            .entry(cell.row_node)
            .or_insert((rect.y, rect.y + rect.height));
        entry.0 = entry.0.min(rect.y);
        entry.1 = entry.1.max(rect.y + rect.height);
    }

    let mut row_rects: HashMap<u32, Rect> = HashMap::with_capacity(plan.rows.len());
    let mut cursor_y = content_y;
    for &row_node in &plan.rows {
        let (y, bottom) = row_bounds.get(&row_node).copied().unwrap_or((cursor_y, cursor_y));
        cursor_y = bottom.max(y);
        row_rects.insert(
            row_node,
            Rect {
                x: content_x,
                y,
                width: content_w,
                height: (bottom - y).max(0.0),
            },
        );
    }

    for (group_node, group_rows) in &plan.groups {
        let group_rect = group_node.and_then(|group| {
            let mut min_y = f32::INFINITY;
            let mut max_bottom = f32::NEG_INFINITY;
            for row in group_rows {
                if let Some(r) = row_rects.get(row) {
                    min_y = min_y.min(r.y);
                    max_bottom = max_bottom.max(r.y + r.height);
                }
            }
            let rect = if min_y.is_finite() {
                Rect {
                    x: content_x,
                    y: min_y,
                    width: content_w,
                    height: (max_bottom - min_y).max(0.0),
                }
            } else {
                Rect {
                    x: content_x,
                    y: content_y,
                    width: content_w,
                    height: 0.0,
                }
            };
            if let Some(group_taffy) = state.nodes[group as usize].taffy_node {
                state.layout_tree.set_wrapper_layout(group_taffy, rect);
            }
            Some(rect)
        });

        for &row_node in group_rows {
            let Some(row_taffy) = state.nodes[row_node as usize].taffy_node else {
                continue;
            };
            let Some(row_rect) = row_rects.get(&row_node).copied() else {
                continue;
            };
            let local = match group_rect {
                Some(group) => Rect {
                    x: row_rect.x - group.x,
                    y: row_rect.y - group.y,
                    width: row_rect.width,
                    height: row_rect.height,
                },
                None => row_rect,
            };
            state.layout_tree.set_wrapper_layout(row_taffy, local);
        }
    }
}
