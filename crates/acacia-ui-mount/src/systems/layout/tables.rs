use crate::MountedUiInstance;
use acacia_ui_core::compiled::table::CompiledColumnWidth;
use acacia_ui_layout::computed_to_taffy;

pub fn prepare(state: &mut MountedUiInstance) {
    super::static_tables::prepare(state);
    for table in &state.tables {
        let Some(parent) = state.nodes[table.view as usize].taffy_node else {
            continue;
        };
        let width = state.layout_tree.layout(parent).width;
        let fixed: f32 = table
            .columns
            .iter()
            .filter_map(|column| match column.width {
                CompiledColumnWidth::Fixed(value) => Some(value),
                _ => None,
            })
            .sum();
        let fractions: f32 = table
            .columns
            .iter()
            .filter_map(|column| match column.width {
                CompiledColumnWidth::Fraction(value) => Some(value),
                _ => None,
            })
            .sum();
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
        for column in &table.columns {
            let width = match column.width {
                CompiledColumnWidth::Fixed(value) => value,
                CompiledColumnWidth::Fraction(value) => available * value / fractions.max(f32::EPSILON),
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
