use crate::MountedUiInstance;
use acacia_ui_layout::computed_to_taffy;
use acacia_ui_style::LengthPercentageAuto;

enum ResolvedColumnWidth {
    Fixed(f32),
    Auto,
}

fn col_nodes(state: &MountedUiInstance, table_view: u32) -> Vec<u32> {
    let view = state.view();
    let mut cols = Vec::new();
    for &child in view.children(table_view) {
        let tag = view.node(child).tag.as_str();
        if tag == "col" {
            cols.push(child);
        } else if tag == "colgroup" {
            for &col in view.children(child) {
                if view.node(col).tag == "col" {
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
    for table_index in 0..state.tables.len() {
        let table_view = state.tables[table_index].view;
        let Some(parent) = state.view().live_node(table_view).and_then(|n| n.state().taffy_node) else {
            continue;
        };
        let width = state.layout_tree.layout(parent).width;
        let cols = col_nodes(state, table_view);
        let widths: Vec<ResolvedColumnWidth> = state.tables[table_index]
            .columns
            .iter()
            .enumerate()
            .map(|(col_idx, column)| {
                let col_w = cols
                    .get(col_idx)
                    .and_then(|&col| resolved_width(state.style(col).width, width));
                let header_w = resolved_width(state.style(column.header).width, width);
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
            .position(|view| view.element == table_view)
        else {
            continue;
        };
        if let Some(projection) = state.collections.projection_mut(view) {
            projection.table_width = width;
        } else {
            continue;
        }
        let updates = {
            let projection = state.collections.projection(view).expect("checked projection");
            let mut updates = Vec::new();
            for (column, col_width) in state.tables[table_index].columns.iter().zip(widths) {
                let width = match col_width {
                    ResolvedColumnWidth::Fixed(value) => value,
                    ResolvedColumnWidth::Auto => available / auto_count.max(1) as f32,
                };
                let cells = projection
                    .mounted
                    .iter()
                    .map(|(_, item)| projection.items[*item].root + column.cell);
                for node in std::iter::once(column.header).chain(cells) {
                    let Some(live) = state.view().live_node(node) else {
                        continue;
                    };
                    let Some(id) = live.state().taffy_node else {
                        continue;
                    };
                    let mut style = computed_to_taffy(live.style());
                    style.box_sizing = taffy::BoxSizing::BorderBox;
                    style.size.width = taffy::Dimension::length(width);
                    style.min_size.width = taffy::LengthPercentageAuto::length(width);
                    style.max_size.width = taffy::LengthPercentageAuto::length(width);
                    style.flex_grow = 0.0;
                    style.flex_shrink = 0.0;
                    style.flex_basis = taffy::Dimension::length(width);
                    updates.push((id, style));
                }
            }
            updates
        };
        for (id, style) in updates {
            state.layout_tree.set_style(id, style);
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
        let Some(parent) = state.view().live_node(table.view).and_then(|n| n.state().taffy_node) else {
            return false;
        };
        (state.layout_tree.layout(parent).width - projection.table_width).abs() > 0.01
    })
}

pub(super) fn sync_wrappers(state: &mut MountedUiInstance) {
    super::static_tables::sync_wrappers(state);
}
