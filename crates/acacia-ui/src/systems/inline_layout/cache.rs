//! Formatted contexts kept from one layout to the next.
//!
//! Shaping is what formatting a context costs, and most layouts run because
//! something somewhere else in the document moved. So a context keeps what it
//! was last formatted into, and is formatted again only once something it reads
//! has moved: the text and style of what is on its lines, the size of a box
//! between them, or the width they are broken to.

use std::collections::HashMap;

use acacia_ui_text::FontSystem;

use crate::mounted::MountedUiInstance;

use super::format::{self, FormattedContext, InlineItem};

/// What every context was last formatted into, once at its intrinsic width and
/// once at the width it was last laid out at.
///
/// It belongs to the inline layout it was formatted for, so a scaffold rebuilt
/// from scratch starts without it.
#[derive(Default)]
pub(crate) struct FormatCache {
    entries: HashMap<(u32, bool), Entry>,
}

struct Entry {
    key: Key,
    formatted: FormattedContext,
}

/// Everything a layout can move that a context was formatted from.
///
/// The fonts it was shaped with are not here: a font database that gains faces
/// drops every entry instead.
#[derive(PartialEq)]
struct Key {
    width: u32,
    /// The root, every text run on the lines and every inline element around
    /// one, with the layout revision each was read at. Any of them marked for
    /// layout since reads differently.
    reads: Vec<(u32, u64)>,
    /// Every box on the lines, with the size it took there.
    boxes: Vec<(u32, [u32; 2])>,
}

impl Key {
    fn of(state: &MountedUiInstance, root: u32, width: f32, items: &[InlineItem]) -> Self {
        let read = |node: u32| (node, state.nodes[node as usize].layout_revision);
        let mut key = Self {
            width: width.to_bits(),
            reads: vec![read(root)],
            boxes: Vec::new(),
        };
        for item in items {
            match item {
                InlineItem::Text { node, owners, .. } => {
                    key.reads.push(read(*node));
                    key.reads.extend(owners.iter().map(|&owner| read(owner)));
                }
                InlineItem::Box { node, size } => {
                    key.boxes.push((*node, size.map(f32::to_bits)));
                }
            }
        }
        key
    }
}

impl FormatCache {
    /// Forget everything formatted, for a change no node records.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

/// `root` formatted at `width`, or the result it was last formatted into there
/// while nothing that result was formatted from has moved.
pub(super) fn formatted<'a>(
    state: &'a mut MountedUiInstance,
    root: u32,
    width: f32,
    font_system: &mut FontSystem,
) -> &'a FormattedContext {
    let items = format::collect_context(state, root, width);
    let key = Key::of(state, root, width, &items);
    let slot = (root, width.is_finite());
    let kept = state
        .inline_layout
        .formatted
        .entries
        .get(&slot)
        .is_some_and(|entry| entry.key == key);
    if !kept {
        let formatted = format::format_context(state, root, width, items, font_system);
        state
            .inline_layout
            .formatted
            .entries
            .insert(slot, Entry { key, formatted });
    }
    &state.inline_layout.formatted.entries[&slot].formatted
}

#[cfg(test)]
impl FormatCache {
    /// The shape `node` took when `root` was last formatted at the width it was
    /// laid out at. A context formatted again holds a newly allocated one.
    pub(crate) fn laid_out_shape(
        &self,
        root: u32,
        node: u32,
    ) -> Option<&acacia_ui_text::ShapedText> {
        self.entries.get(&(root, true))?.formatted.shapes.get(&node)
    }
}
