mod calc_style;
pub mod convert;
pub mod dirty;
pub mod order;
pub mod table;
pub mod tree;

pub use calc_style::{AnchoredSizes, LayoutStyle};
pub use convert::{
    DEFAULT_SCROLLBAR_WIDTH, THIN_SCROLLBAR_WIDTH, computed_to_taffy, computed_to_taffy_for_element,
    establishes_fixed_containing_block, scrollbar_bar_thickness,
};
pub use dirty::DirtyFlags;
pub use order::{VisualOrder, orders_children};
pub use table::{
    CellAlign, CollapsedBorders, CollapsedSegment, RowGroupKind, TableBox, TableCellSlot, TableCellSpec, TableFormat,
    TableGeometry, TableRole, TableSpans, table_box,
};
pub use tree::inline::{AtomicLayout, InlineContext, InlineLayoutDelegate, InlineOutput, InlineWidth};
pub use tree::{LayoutError, LayoutTree, UINodeData, entity_to_node_id, node_id_to_entity};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
