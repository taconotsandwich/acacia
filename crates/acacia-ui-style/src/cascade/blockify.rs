use acacia_core::Entity;

use crate::computed::ComputedStyle;
use crate::property::{Display, Float, Position};
use crate::selector::DomAccess;

/// CSS Display 3 §2.7 Table 1 blockification of outer display types.
pub fn blockify_display(display: Display) -> Display {
    match display {
        Display::Inline
        | Display::InlineBlock
        | Display::TableRowGroup
        | Display::TableHeaderGroup
        | Display::TableFooterGroup
        | Display::TableRow
        | Display::TableCell
        | Display::TableCaption
        | Display::TableColumn
        | Display::TableColumnGroup => Display::Block,
        Display::InlineFlex => Display::Flex,
        Display::InlineGrid => Display::Grid,
        Display::InlineTable => Display::Table,
        Display::Block
        | Display::Flex
        | Display::Grid
        | Display::FlowRoot
        | Display::ListItem
        | Display::Table
        | Display::None
        | Display::Contents => display,
    }
}

/// Effective layout parent `display`, skipping `display: contents` ancestors.
pub(super) fn layout_parent_display(
    dom: &dyn DomAccess,
    node_index: Entity,
    parent_style: Option<&ComputedStyle>,
) -> Option<Display> {
    let parent = parent_style?;
    if parent.display != Display::Contents {
        return Some(parent.display);
    }
    let mut anc = dom.parent_idx(node_index).and_then(|p| dom.parent_idx(p));
    while let Some(idx) = anc {
        if let Some(display) = dom.computed_display(idx)
            && display != Display::Contents
        {
            return Some(display);
        }
        anc = dom.parent_idx(idx);
    }
    None
}

/// Effective layout parent `display` for `::before` / `::after`, whose
/// originating element is `node_index`.
pub(super) fn pseudo_layout_parent_display(
    dom: &dyn DomAccess,
    node_index: Entity,
    element_style: &ComputedStyle,
) -> Option<Display> {
    if element_style.display != Display::Contents {
        return Some(element_style.display);
    }
    let mut anc = dom.parent_idx(node_index);
    while let Some(idx) = anc {
        if let Some(display) = dom.computed_display(idx)
            && display != Display::Contents
        {
            return Some(display);
        }
        anc = dom.parent_idx(idx);
    }
    None
}

/// Apply CSS Display 3 §2.7 / CSS 2.1 §9.7 display blockification.
pub(super) fn apply_blockification(style: &mut ComputedStyle, parent_display: Option<Display>, is_root: bool) {
    if style.display == Display::None {
        return;
    }
    if is_root {
        style.display = if style.display == Display::Contents {
            Display::Block
        } else {
            blockify_display(style.display)
        };
        return;
    }
    let in_flex_or_grid = matches!(
        parent_display,
        Some(Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid)
    );
    if matches!(style.position, Position::Absolute | Position::Fixed) || style.float != Float::None || in_flex_or_grid {
        style.display = blockify_display(style.display);
    }
}
