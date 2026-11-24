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
    revision: u64,
}

pub(super) struct Entry {
    key: Key,
    input_revision: u64,
    boxes: Vec<(u32, u64, u64)>,
    pub(super) formatted: FormattedContext,
    pub(super) revision: u64,
}

/// Everything a layout can move that a context was formatted from.
///
/// The fonts it was shaped with are not here: a font database that gains faces
/// drops every entry instead.
#[derive(PartialEq)]
struct Key {
    width: u32,
    hidden: bool,
    reads: Vec<crate::canvas_state::TextMeasureKey>,
    owners: Vec<(u32, [acacia_ui_style::LengthPercentage; 8])>,
    alignment: acacia_ui_style::TextAlign,
    /// Every box on the lines, with the size it took there.
    boxes: Vec<(u32, [u32; 2])>,
}

impl Key {
    fn of(
        state: &MountedUiInstance,
        root: u32,
        width: f32,
        items: &[InlineItem],
        hidden: bool,
    ) -> Self {
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::InlineKey(root));
        let root_style = state.style(root);
        let read = |node: u32| {
            super::super::layout::text_measure_key(
                node,
                0,
                state.text_at(node).unwrap_or_default(),
                state.style(node),
                super::super::layout::text_direction(root_style),
                super::super::layout::line_overflow(root_style.text_overflow, width),
            )
        };
        let mut key = Self {
            width: width.to_bits(),
            hidden,
            reads: vec![read(root)],
            owners: Vec::new(),
            alignment: root_style.text_align,
            boxes: Vec::new(),
        };
        for item in items {
            match item {
                InlineItem::Text { node, owners, .. } => {
                    key.reads.push(read(*node));
                    for &owner in owners {
                        let style = state.style(owner);
                        key.owners.push((
                            owner,
                            [
                                style.padding.top,
                                style.padding.right,
                                style.padding.bottom,
                                style.padding.left,
                                style.border_width.top,
                                style.border_width.right,
                                style.border_width.bottom,
                                style.border_width.left,
                            ],
                        ));
                    }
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
    pub(super) fn laid_out(&self, root: u32) -> &FormattedContext {
        &self.entries[&(root, true)].formatted
    }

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
) -> &'a Entry {
    // An ancestor can hide this context without changing the text or style
    // the context reads. Keep that visibility in the cache key as well.
    let mut hidden = false;
    let mut ancestor = Some(root);
    while let Some(node) = ancestor {
        if state.style(node).display == acacia_ui_style::Display::None {
            hidden = true;
            break;
        }
        ancestor = state.view().parent(node);
    }
    let slot = (root, width.is_finite());
    let input_revision = state.inline_layout.contexts[&root].input_revision;
    let kept = state
        .inline_layout
        .formatted
        .entries
        .get(&slot)
        .is_some_and(|entry| {
            entry.input_revision == input_revision
                && entry.key.width == width.to_bits()
                && entry.key.hidden == hidden
                && entry.boxes.iter().all(|&(node, size, intrinsic)| {
                    box_revisions(state, node, width.is_finite()) == (size, intrinsic)
                })
        });
    if !kept {
        let items = if hidden {
            Vec::new()
        } else {
            super::collect::collect_context(state, root, width)
        };
        let key = Key::of(state, root, width, &items, hidden);
        let boxes = key
            .boxes
            .iter()
            .map(|&(node, _)| {
                let (size, intrinsic) = box_revisions(state, node, width.is_finite());
                (node, size, intrinsic)
            })
            .collect();
        if let Some(entry) = state
            .inline_layout
            .formatted
            .entries
            .get_mut(&slot)
            .filter(|entry| entry.key == key)
        {
            entry.input_revision = input_revision;
            entry.boxes = boxes;
            return &state.inline_layout.formatted.entries[&slot];
        }
        let formatted = if hidden {
            FormattedContext::default()
        } else {
            format::format_context(state, root, width, items, font_system)
        };
        let cache = &mut state.inline_layout.formatted;
        cache.revision = cache
            .revision
            .checked_add(1)
            .expect("inline format revision exhausted");
        cache.entries.insert(
            slot,
            Entry {
                key,
                input_revision,
                boxes,
                formatted,
                revision: cache.revision,
            },
        );
    }
    &state.inline_layout.formatted.entries[&slot]
}

fn box_revisions(state: &MountedUiInstance, node: u32, finite: bool) -> (u64, u64) {
    let size = state.nodes[node as usize]
        .taffy_node
        .map_or(0, |node| state.layout_tree.node_data(node).size_revision);
    let intrinsic = state
        .inline_layout
        .contexts
        .get(&node)
        .map_or(0, |context| {
            if finite {
                context.intrinsic_revision
            } else {
                context.natural_revision
            }
        });
    (size, intrinsic)
}
