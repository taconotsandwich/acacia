use crate::MountedUiInstance;
use acacia_ui_layout::computed_to_taffy;
use acacia_ui_style::LengthPercentageAuto;

enum ResolvedColumnWidth {
    Fixed(f32),
    Auto,
}

fn col_nodes(state: &MountedUiInstance, table_view: u32) -> Vec<u32> {
    let mut cols = Vec::new();
    for &child in &state.dom.nodes[table_view as usize].children {
        let tag = state.dom.nodes[child as usize].tag.as_str();
        if tag == "col" {
            cols.push(child);
        } else if tag == "colgroup" {
            for &col in &state.dom.nodes[child as usize].children {
                if state.dom.nodes[col as usize].tag == "col" {
                    cols.push(col);
                }
            }
        }
    }
    cols
}

fn resolved_width(style_width: LengthPercentageAuto, table_width: f32) -> Option<f32> {
    match style_width {
        LengthPercentageAuto::Px(value) if value.is_finite() && value >= 0.0 => Some(value),
        LengthPercentageAuto::Percent(pct) if pct.is_finite() && pct >= 0.0 => {
            Some((table_width * pct / 100.0).max(0.0))
        }
        LengthPercentageAuto::Calc(calc) => {
            let value = calc.evaluate(table_width);
            (value.is_finite() && value >= 0.0).then_some(value)
        }
        _ => None,
    }
}

pub fn prepare(state: &mut MountedUiInstance) {
    super::static_tables::prepare(state);
    for table in &state.tables {
        let Some(parent) = state.nodes[table.view as usize].taffy_node else {
            continue;
        };
        let width = state.layout_tree.layout(parent).width;
        let cols = col_nodes(state, table.view);
        let widths: Vec<ResolvedColumnWidth> = table
            .columns
            .iter()
            .enumerate()
            .map(|(col_idx, column)| {
                let col_w = cols
                    .get(col_idx)
                    .and_then(|&col| resolved_width(state.nodes[col as usize].computed_style.width, width));
                let header_w = resolved_width(state.nodes[column.header as usize].computed_style.width, width);
                match col_w.or(header_w) {
                    Some(px) => ResolvedColumnWidth::Fixed(px),
                    None => ResolvedColumnWidth::Auto,
                }
            })
            .collect();
        let fixed: f32 = widths
            .iter()
            .filter_map(|col| match col {
                ResolvedColumnWidth::Fixed(value) => Some(*value),
                ResolvedColumnWidth::Auto => None,
            })
            .sum();
        let auto_count = widths
            .iter()
            .filter(|col| matches!(col, ResolvedColumnWidth::Auto))
            .count();
        let available = (width - fixed).max(0.0);
        let Some(view) = state
            .collection_views
            .iter()
            .position(|view| view.element == table.view)
        else {
            continue;
        };
        let Some(projection) = state.collections.projection_mut(view) else {
            continue;
        };
        projection.table_width = width;
        for (column, col_width) in table.columns.iter().zip(widths) {
            let width = match col_width {
                ResolvedColumnWidth::Fixed(value) => value,
                ResolvedColumnWidth::Auto => available / auto_count.max(1) as f32,
            };
            let cells = projection
                .mounted
                .iter()
                .map(|(_, item)| projection.items[*item].root + column.cell);
            for node in std::iter::once(column.header).chain(cells) {
                let node = &state.nodes[node as usize];
                let Some(id) = node.taffy_node else {
                    continue;
                };
                let mut style = computed_to_taffy(&node.computed_style);
                style.box_sizing = taffy::BoxSizing::BorderBox;
                style.size.width = taffy::Dimension::length(width);
                style.min_size.width = taffy::LengthPercentageAuto::length(width);
                style.max_size.width = taffy::LengthPercentageAuto::length(width);
                style.flex_grow = 0.0;
                style.flex_shrink = 0.0;
                style.flex_basis = taffy::Dimension::length(width);
                state.layout_tree.set_style(id, style);
            }
        }
    }
}

pub fn settle(state: &MountedUiInstance) -> bool {
    state.tables.iter().any(|table| {
        let Some(view) = state
            .collection_views
            .iter()
            .position(|view| view.element == table.view)
        else {
            return false;
        };
        let Some(projection) = state.collections.projection(view) else {
            return false;
        };
        let Some(parent) = state.nodes[table.view as usize].taffy_node else {
            return false;
        };
        (state.layout_tree.layout(parent).width - projection.table_width).abs() > 0.01
    })
}

pub(super) fn sync_wrappers(state: &mut MountedUiInstance) {
    super::static_tables::sync_wrappers(state);
}
