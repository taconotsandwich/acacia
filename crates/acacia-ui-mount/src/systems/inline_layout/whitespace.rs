//! Whether a text node holds anything CSS white-space processing keeps
//! (CSS Text 3 §4.1). The compiler keeps every authored text node, so this
//! one rule decides whether whitespace-only text lays out, from the
//! `white-space` it resolves to and the box it sits in.

use acacia_text::WhiteSpace;
use acacia_ui_style::Display;

use crate::mounted::MountedDom;

/// Whether the text node `node` holds content once its `white-space` has
/// collapsed what it collapses.
pub(super) fn text_contributes(view: MountedDom<'_>, node: u32) -> bool {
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

/// Flexbox §4 and Grid §6 omit whitespace-only anonymous items, and CSS 2.1
/// §17.2.1 treats whitespace-only text among table parts as `display: none`,
/// whatever its `white-space`.
fn in_box_that_drops_whitespace(view: MountedDom<'_>, node: u32) -> bool {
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

/// Collapsible spaces and tabs go under `normal`, `nowrap` and `pre-line`;
/// segment breaks under `normal` and `nowrap`. Non-breaking spaces and the
/// other Unicode spaces are never collapsible.
fn text_has_content(text: &str, mode: WhiteSpace) -> bool {
    text.chars().any(|character| match character {
        ' ' | '\t' => mode.preserves_spaces(),
        '\n' | '\r' => mode.preserves_breaks(),
        _ => true,
    })
}
