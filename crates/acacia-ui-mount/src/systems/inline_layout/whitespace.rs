//! Whether a text node holds anything CSS white-space processing keeps (CSS Text 3 §4.1).

use acacia_core::Entity;
use acacia_text::WhiteSpace;
use acacia_ui_style::Display;

use crate::ecs_dom::UITreeView;

pub(super) fn text_contributes(view: UITreeView<'_, '_>, node: Entity) -> bool {
    let Some(text) = view.text(node) else {
        return false;
    };
    let mode = if in_box_that_drops_whitespace(view, node) {
        WhiteSpace::Normal
    } else {
        view.style(node).white_space
    };
    text_has_content(text, mode)
}

fn in_box_that_drops_whitespace(view: UITreeView<'_, '_>, node: Entity) -> bool {
    std::iter::successors(view.parent(node), |&parent| view.parent(parent))
        .find(|&parent| view.style(parent).display != Display::Contents)
        .is_some_and(|parent| {
            matches!(
                view.style(parent).display,
                Display::Flex
                    | Display::InlineFlex
                    | Display::Grid
                    | Display::InlineGrid
                    | Display::Table
                    | Display::InlineTable
                    | Display::TableHeaderGroup
                    | Display::TableRowGroup
                    | Display::TableFooterGroup
                    | Display::TableRow
                    | Display::TableColumnGroup
                    | Display::TableColumn
            )
        })
}

fn text_has_content(text: &str, mode: WhiteSpace) -> bool {
    text.chars().any(|character| match character {
        ' ' | '\t' => mode.preserves_spaces(),
        '\n' | '\r' => mode.preserves_breaks(),
        _ => true,
    })
}
