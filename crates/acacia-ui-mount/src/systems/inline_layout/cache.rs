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
    entries: HashMap<(u32, usize, bool), Entry>,
    revision: u64,
}

pub struct Entry {
    key: Key,
    input_revision: u64,
    boxes: Vec<(u32, u64, u64, u64)>,
    pub(super) formatted: FormattedContext,
    pub revision: u64,
}

/// Everything a layout can move that a context was formatted from.
///
/// The fonts it was shaped with are not here: a font database that gains faces
/// drops every entry instead.
#[derive(PartialEq)]
struct OwnerKey {
    node: u32,
    margin: [acacia_ui_style::LengthPercentageAuto; 4],
    edges: [acacia_ui_style::LengthPercentage; 8],
    decoration_break: acacia_ui_style::BoxDecorationBreak,
    vertical_align: acacia_ui_style::VerticalAlign,
    position: acacia_ui_style::Position,
    inset: [acacia_ui_style::LengthPercentageAuto; 4],
}

#[derive(PartialEq)]
struct BoxKey {
    node: u32,
    size: [u32; 2],
    margin: [acacia_ui_style::LengthPercentageAuto; 4],
    vertical_align: acacia_ui_style::VerticalAlign,
    position: acacia_ui_style::Position,
    inset: [acacia_ui_style::LengthPercentageAuto; 4],
    baseline: u32,
}

#[derive(PartialEq)]
struct Key {
    width: u32,
    container_height: u32,
    hidden: bool,
    reads: Vec<crate::canvas_state::TextMeasureKey>,
    owners: Vec<OwnerKey>,
    alignment: acacia_ui_style::TextAlign,
    /// Every box on the lines, with its size, margins, vertical-align, and baseline.
    boxes: Vec<BoxKey>,
    direction: acacia_ui_style::Direction,
    text_indent_bits: [u32; 2],
}

impl Key {
    fn of(state: &MountedUiInstance, root: u32, width: f32, items: &[InlineItem], hidden: bool) -> Self {
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::InlineKey(root));
        let root_style = state.style(root);
        let container_height = super::collect::definite_content_height(state, root, width).to_bits();
        let dir = super::super::layout::text_direction(root_style);
        let overflow = super::super::layout::line_overflow(root_style.text_overflow, root_style.overflow().x, width);
        let read_styled = |node: u32, text: &str, style: &acacia_ui_style::ComputedStyle| {
            super::super::layout::text_measure_key(node, 0, text, style, dir, overflow)
        };
        let mut key = Self {
            width: width.to_bits(),
            container_height,
            hidden,
            reads: vec![read_styled(root, state.text_at(root).unwrap_or_default(), root_style)],
            owners: Vec::new(),
            alignment: root_style.text_align,
            boxes: Vec::new(),
            direction: dir,
            text_indent_bits: [
                root_style.text_indent.resolve(0.0).to_bits(),
                root_style.text_indent.resolve(100.0).to_bits(),
            ],
        };
        for item in items {
            match item {
                InlineItem::Text {
                    node,
                    owners,
                    pseudo,
                    text,
                    ..
                } => {
                    let style = super::edges::item_style(state, *node, *pseudo);
                    key.reads.push(read_styled(*node, text.source(), style));
                    for &owner in owners {
                        key.push_owner(state, owner);
                    }
                    if *node != root && state.dom().node(*node).is_element() {
                        key.push_owner(state, *node);
                    }
                }
                InlineItem::Break { node, owners } | InlineItem::Wbr { node, owners } => {
                    key.push_owner(state, *node);
                    for &owner in owners {
                        key.push_owner(state, owner);
                    }
                }
                InlineItem::Box { node, owners, size } => {
                    let style = state.style(*node);
                    let baseline = super::edges::box_baseline_in_border_box(state, *node, size[1]);
                    key.boxes.push(BoxKey {
                        node: *node,
                        size: size.map(f32::to_bits),
                        margin: [
                            style.margin.top,
                            style.margin.right,
                            style.margin.bottom,
                            style.margin.left,
                        ],
                        vertical_align: style.vertical_align,
                        position: style.position,
                        inset: [style.inset.top, style.inset.right, style.inset.bottom, style.inset.left],
                        baseline: baseline.to_bits(),
                    });
                    for &owner in owners {
                        key.push_owner(state, owner);
                    }
                }
            }
        }
        key
    }

    fn push_owner(&mut self, state: &MountedUiInstance, owner: u32) {
        let style = state.style(owner);
        self.owners.push(OwnerKey {
            node: owner,
            margin: [
                style.margin.top,
                style.margin.right,
                style.margin.bottom,
                style.margin.left,
            ],
            edges: [
                style.padding.top,
                style.padding.right,
                style.padding.bottom,
                style.padding.left,
                style.border_width.top,
                style.border_width.right,
                style.border_width.bottom,
                style.border_width.left,
            ],
            decoration_break: style.box_decoration_break,
            vertical_align: style.vertical_align,
            position: style.position,
            inset: [style.inset.top, style.inset.right, style.inset.bottom, style.inset.left],
        });
    }
}

impl FormatCache {
    pub fn laid_out(&self, root: u32, run_index: usize) -> &FormattedContext {
        &self.entries[&(root, run_index, true)].formatted
    }

    /// Forget everything formatted, for a change no node records.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Drop formatted cache entries for roots that `drop_root` names.
    pub(crate) fn remove_roots(&mut self, drop_root: &impl Fn(u32) -> bool) {
        self.entries.retain(|&(root, _, _), _| !drop_root(root));
    }
}

/// `root`'s `run_index` formatted at `width`, or the result it was last formatted into there
/// while nothing that result was formatted from has moved.
pub(super) fn formatted<'a>(
    state: &'a mut MountedUiInstance,
    root: u32,
    run_index: usize,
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
    let slot = (root, run_index, width.is_finite());
    let container_height = super::collect::definite_content_height(state, root, width).to_bits();
    let input_revision = state.inline_layout.context_at(root, run_index).input_revision;
    let kept = state.inline_layout.formatted.entries.get(&slot).is_some_and(|entry| {
        entry.input_revision == input_revision
            && entry.key.width == width.to_bits()
            && entry.key.container_height == container_height
            && entry.key.hidden == hidden
            && entry.boxes.iter().all(|&(node, size, base, intrinsic)| {
                box_revisions(state, node, width.is_finite()) == (size, base, intrinsic)
            })
    });
    if !kept {
        let items = if hidden {
            Vec::new()
        } else {
            super::collect::collect_context_run(state, root, run_index, width)
        };
        let key = Key::of(state, root, width, &items, hidden);
        let boxes = key
            .boxes
            .iter()
            .map(|entry| {
                let (size, base, intrinsic) = box_revisions(state, entry.node, width.is_finite());
                (entry.node, size, base, intrinsic)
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
        cache.revision = cache.revision.checked_add(1).expect("inline format revision exhausted");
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

fn box_revisions(state: &MountedUiInstance, node: u32, finite: bool) -> (u64, u64, u64) {
    let (size, base) = state
        .view()
        .live_node(node)
        .and_then(|live| live.state().taffy_node)
        .map_or((0, 0), |node| {
            let data = state.layout_tree.node_data(node);
            (data.size_revision, data.baseline_revision)
        });
    let intrinsic = state.inline_layout.contexts.get(&node).map_or(0, |context| {
        if finite {
            context.intrinsic_revision
        } else {
            context.natural_revision
        }
    });
    (size, base, intrinsic)
}
