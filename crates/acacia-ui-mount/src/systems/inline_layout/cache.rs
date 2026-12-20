//! Formatted contexts kept from one layout to the next.
//!
//! Shaping is what formatting a context costs, and most layouts run because
//! something somewhere else in the document moved. So a context keeps what it
//! was last formatted into, and is formatted again only once something it reads
//! has moved: the text and style of what is on its lines, the size of a box
//! between them, or the width they are broken to.

use std::collections::HashMap;

use acacia_ui_text::FontSystem;

use crate::mounted::MountedUIInstance;

use super::format::{self, FormattedContext, InlineItem, LineSpace};

/// Which of a context's formattings an entry holds: the layout measures a
/// context at its max-content width and at other widths, and lays it out
/// at one, so each keeps its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Slot {
    MaxContent,
    Measured,
    LaidOut,
}

/// What every context was last formatted into, per [`Slot`].
///
/// It belongs to the inline layout it was formatted for, so a scaffold rebuilt
/// from scratch starts without it.
#[derive(Default)]
pub(crate) struct FormatCache {
    entries: HashMap<(u32, usize, Slot), Entry>,
    revision: u64,
}

pub struct Entry {
    key: Key,
    input_revision: u64,
    /// Whether the lines were shortened beside floats, which the key does
    /// not hold, so the entry is never reused.
    beside_floats: bool,
    pub(super) formatted: FormattedContext,
    pub revision: u64,
}

/// Everything a layout can move that a context was formatted from.
///
/// The fonts it was shaped with are not here: a font database that gains faces
/// drops every entry instead.
#[derive(Clone, PartialEq)]
struct OwnerKey {
    node: u32,
    margin: [acacia_ui_style::LengthPercentageAuto; 4],
    edges: [acacia_ui_style::LengthPercentage; 8],
    decoration_break: acacia_ui_style::BoxDecorationBreak,
    vertical_align: acacia_ui_style::VerticalAlign,
    position: acacia_ui_style::Position,
    inset: [acacia_ui_style::LengthPercentageAuto; 4],
    /// Which side the box starts on, and the level it opens for its
    /// content.
    direction: acacia_ui_style::Direction,
    unicode_bidi: acacia_ui_style::UnicodeBidi,
}

#[derive(Clone, PartialEq)]
struct BoxKey {
    node: u32,
    pseudo: Option<acacia_ui_style::PseudoElement>,
    size: [u32; 2],
    margin: [acacia_ui_style::LengthPercentageAuto; 4],
    vertical_align: acacia_ui_style::VerticalAlign,
    position: acacia_ui_style::Position,
    inset: [acacia_ui_style::LengthPercentageAuto; 4],
    baseline: u32,
}

#[derive(Clone, PartialEq)]
struct Key {
    width: u32,
    slack: u32,
    container_height: u32,
    reads: Vec<crate::canvas_state::TextMeasureKey>,
    owners: Vec<OwnerKey>,
    alignment: acacia_ui_style::TextAlign,
    /// Every box on the lines, with its size, margins, vertical-align, and baseline.
    boxes: Vec<BoxKey>,
    direction: acacia_ui_style::Direction,
    text_indent_bits: [u32; 2],
}

impl Key {
    fn of(state: &MountedUIInstance, root: u32, space: LineSpace<'_>, items: &[InlineItem]) -> Self {
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::InlineKey(root));
        let root_style = state.style(root);
        let width = space.width;
        let dir = super::super::layout::text_direction(root_style);
        let overflow = super::super::layout::line_overflow(root_style.text_overflow, root_style.overflow().x, width);
        let read_styled = |node: u32, text: &str, style: &acacia_ui_style::ComputedStyle| {
            super::super::layout::text_measure_key(
                node,
                0,
                text,
                style,
                state.view().line_height(style, style.font_size),
                style.direction,
                overflow,
            )
        };
        let mut key = Self {
            width: width.to_bits(),
            slack: space.slack.to_bits(),
            container_height: space.container_height.to_bits(),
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
                InlineItem::Box {
                    node,
                    pseudo,
                    owners,
                    size,
                    baseline,
                } => {
                    let style = super::edges::item_style(state, *node, *pseudo);
                    let baseline = super::edges::box_baseline_in_border_box(style, size[1], *baseline);
                    key.boxes.push(BoxKey {
                        node: *node,
                        pseudo: *pseudo,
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

    fn push_owner(&mut self, state: &MountedUIInstance, owner: u32) {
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
            direction: style.direction,
            unicode_bidi: style.unicode_bidi,
        });
    }
}

/// How far apart a box's width and the width a measure found its lines can
/// be and still be one width: the sixty-fourth of a pixel the web lays out
/// in. A box sized from a measure comes back from layout's f32 arithmetic --
/// its padding and border added, then taken off -- a few units in the last
/// place either side of it, well inside this.
const SAME_WIDTH: f32 = 1.0 / 64.0;

impl FormatCache {
    /// What `root`'s `run_index` was last laid out into.
    pub(super) fn laid_out(&self, root: u32, run_index: usize) -> Option<&Entry> {
        self.entries.get(&(root, run_index, Slot::LaidOut))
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

/// `root`'s `run_index` holding `items` formatted into `space`, or what it
/// was last formatted into there while nothing that result was formatted
/// from has moved. A formatting another slot holds from the same inputs is
/// copied rather than formatted again.
pub(super) fn formatted<'a>(
    state: &'a mut MountedUIInstance,
    root: u32,
    run_index: usize,
    slot: Slot,
    space: LineSpace<'_>,
    items: Vec<InlineItem>,
    font_system: &mut FontSystem,
) -> &'a Entry {
    let index = (root, run_index, slot);
    let input_revision = state.inline_layout.context_at(root, run_index).input_revision;
    if space.floats.is_some() {
        let key = Key::of(state, root, space, &items);
        let formatted = format::format_context(state, root, space, items, font_system);
        return insert(state, index, key, input_revision, true, formatted, None);
    }
    let kept = state.inline_layout.formatted.entries.get(&index).is_some_and(|entry| {
        !entry.beside_floats
            && entry.input_revision == input_revision
            && entry.key.width == space.width.to_bits()
            && entry.key.slack == space.slack.to_bits()
            && entry.key.container_height == space.container_height.to_bits()
            && boxes_match(state, entry, &items)
    });
    if kept {
        return &state.inline_layout.formatted.entries[&index];
    }
    let key = Key::of(state, root, space, &items);
    let cache = &mut state.inline_layout.formatted;
    if let Some(entry) = cache
        .entries
        .get_mut(&index)
        .filter(|entry| !entry.beside_floats && entry.key == key)
    {
        entry.input_revision = input_revision;
        return &state.inline_layout.formatted.entries[&index];
    }
    let twin = [Slot::MaxContent, Slot::Measured, Slot::LaidOut]
        .into_iter()
        .filter(|&other| other != slot)
        .find_map(|other| {
            cache
                .entries
                .get(&(root, run_index, other))
                .filter(|entry| !entry.beside_floats && entry.key == key)
        })
        .map(|entry| (entry.formatted.clone(), entry.revision));
    match twin {
        Some((formatted, revision)) => insert(state, index, key, input_revision, false, formatted, Some(revision)),
        None => {
            let formatted = format::format_context(state, root, space, items, font_system);
            insert(state, index, key, input_revision, false, formatted, None)
        }
    }
}

/// Whether the boxes on `entry`'s lines are `items`' boxes, at the sizes
/// and baselines they have now.
fn boxes_match(state: &MountedUIInstance, entry: &Entry, items: &[InlineItem]) -> bool {
    let mut boxes = entry.key.boxes.iter();
    items.iter().all(|item| match item {
        InlineItem::Box {
            node,
            pseudo,
            size,
            baseline,
            ..
        } => boxes.next().is_some_and(|key| {
            let style = super::edges::item_style(state, *node, *pseudo);
            let baseline = super::edges::box_baseline_in_border_box(style, size[1], *baseline);
            key.node == *node
                && key.pseudo == *pseudo
                && key.size == size.map(f32::to_bits)
                && key.baseline == baseline.to_bits()
        }),
        _ => true,
    }) && boxes.next().is_none()
}

/// The width `root`'s `run_index`, holding `items`, breaks its lines at in
/// a box `width` wide.
///
/// A box as wide as a measure of the same lines found them, to within
/// [`SAME_WIDTH`], breaks them where that measure broke them -- at the
/// max-content measure's unbounded width, or at the width another measure
/// was given -- so they hold every word the measure put on them, whatever
/// the last bits of the two widths or of the shaper's own sums. Any other
/// box breaks them at its own width.
pub(super) fn break_width(
    state: &MountedUIInstance,
    root: u32,
    run_index: usize,
    width: f32,
    items: &[InlineItem],
) -> f32 {
    let input_revision = state.inline_layout.context_at(root, run_index).input_revision;
    [Slot::MaxContent, Slot::Measured]
        .into_iter()
        .filter_map(|slot| state.inline_layout.formatted.entries.get(&(root, run_index, slot)))
        .find(|entry| {
            !entry.beside_floats
                && entry.input_revision == input_revision
                && (entry.formatted.intrinsic_size[0] - width).abs() <= SAME_WIDTH
                && boxes_match(state, entry, items)
        })
        .map_or(width, |entry| {
            f32::from_bits(entry.key.width) + f32::from_bits(entry.key.slack)
        })
}

/// Keep `formatted` as the entry at `index`, under the revision of the twin
/// it was copied from or, when it was formatted anew, a new one.
fn insert(
    state: &mut MountedUIInstance,
    index: (u32, usize, Slot),
    key: Key,
    input_revision: u64,
    beside_floats: bool,
    formatted: FormattedContext,
    revision: Option<u64>,
) -> &Entry {
    let cache = &mut state.inline_layout.formatted;
    let revision = revision.unwrap_or_else(|| {
        cache.revision = cache.revision.checked_add(1).expect("inline format revision exhausted");
        cache.revision
    });
    cache.entries.insert(
        index,
        Entry {
            key,
            input_revision,
            beside_floats,
            formatted,
            revision,
        },
    );
    &cache.entries[&index]
}
