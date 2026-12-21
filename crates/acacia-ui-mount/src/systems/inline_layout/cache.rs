//! Formatted contexts kept from one layout to the next.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::FontSystem;

use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;

use super::format::{self, FormattedContext, InlineItem, LineSpace};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Slot {
    MaxContent,
    Measured,
    LaidOut,
}

#[derive(Default)]
pub(crate) struct FormatCache {
    entries: HashMap<(Entity, usize, Slot), Entry>,
    revision: u64,
}

pub struct Entry {
    key: Key,
    input_revision: u64,
    beside_floats: bool,
    pub(super) formatted: FormattedContext,
    pub revision: u64,
}

#[derive(Clone, PartialEq)]
struct OwnerKey {
    node: Entity,
    margin: [acacia_ui_style::LengthPercentageAuto; 4],
    edges: [acacia_ui_style::LengthPercentage; 8],
    decoration_break: acacia_ui_style::BoxDecorationBreak,
    vertical_align: acacia_ui_style::VerticalAlign,
    position: acacia_ui_style::Position,
    inset: [acacia_ui_style::LengthPercentageAuto; 4],
    direction: acacia_text::Direction,
    unicode_bidi: acacia_text::UnicodeBidi,
}

#[derive(Clone, PartialEq)]
struct BoxKey {
    node: Entity,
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
    alignment: acacia_text::TextAlign,
    boxes: Vec<BoxKey>,
    direction: acacia_text::Direction,
    text_indent_bits: [u32; 2],
}

impl Key {
    fn of(
        view: UITreeView<'_, '_>,
        state: &MountedUIInstance,
        root: Entity,
        space: LineSpace<'_>,
        items: &[InlineItem],
    ) -> Self {
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::InlineKey(root));
        let root_style = view.style(root);
        let width = space.width;
        let dir = super::super::layout::text_direction(root_style);
        let overflow = super::super::layout::line_overflow(root_style.text_overflow, root_style.overflow().x, width);
        let read_styled = |node: Entity, text: &str, style: &acacia_ui_style::ComputedStyle| {
            super::super::layout::text_measure_key(
                node,
                0,
                text,
                style,
                view.line_height(style, style.font_size),
                style.direction,
                overflow,
            )
        };
        let mut key = Self {
            width: width.to_bits(),
            slack: space.slack.to_bits(),
            container_height: space.container_height.to_bits(),
            reads: vec![read_styled(root, view.text(root).unwrap_or_default(), root_style)],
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
                    let style = super::edges::item_style(view, state, *node, *pseudo);
                    key.reads.push(read_styled(*node, text.source(), style));
                    for &owner in owners {
                        key.push_owner(view, owner);
                    }
                    if *node != root && view.is_element(*node) {
                        key.push_owner(view, *node);
                    }
                }
                InlineItem::Break { node, owners } | InlineItem::Wbr { node, owners } => {
                    key.push_owner(view, *node);
                    for &owner in owners {
                        key.push_owner(view, owner);
                    }
                }
                InlineItem::Box {
                    node,
                    pseudo,
                    owners,
                    size,
                    baseline,
                } => {
                    let style = super::edges::item_style(view, state, *node, *pseudo);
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
                        key.push_owner(view, owner);
                    }
                }
            }
        }
        key
    }

    fn push_owner(&mut self, view: UITreeView<'_, '_>, owner: Entity) {
        let style = view.style(owner);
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

const SAME_WIDTH: f32 = 1.0 / 64.0;

impl FormatCache {
    pub(super) fn laid_out(&self, root: Entity, run_index: usize) -> Option<&Entry> {
        self.entries.get(&(root, run_index, Slot::LaidOut))
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn remove_roots(&mut self, drop_root: &impl Fn(Entity) -> bool) {
        self.entries.retain(|&(root, _, _), _| !drop_root(root));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn formatted<'a>(
    world: &World,
    state: &'a mut MountedUIInstance,
    root: Entity,
    run_index: usize,
    slot: Slot,
    space: LineSpace<'_>,
    items: Vec<InlineItem>,
    font_system: &mut FontSystem,
) -> &'a Entry {
    let index = (root, run_index, slot);
    let input_revision = state.inline_layout.context_at(root, run_index).input_revision;
    if space.floats.is_some() {
        let (key, formatted) = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            let key = Key::of(view, state, root, space, &items);
            let formatted = format::format_context(view, state, root, space, items, font_system);
            (key, formatted)
        };
        return insert(state, index, key, input_revision, true, formatted, None);
    }
    let kept = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        state.inline_layout.formatted.entries.get(&index).is_some_and(|entry| {
            !entry.beside_floats
                && entry.input_revision == input_revision
                && entry.key.width == space.width.to_bits()
                && entry.key.slack == space.slack.to_bits()
                && entry.key.container_height == space.container_height.to_bits()
                && boxes_match(view, state, entry, &items)
        })
    };
    if kept {
        return &state.inline_layout.formatted.entries[&index];
    }
    let key = {
        let views = UIWorldViews::new(world);
        Key::of(views.tree(state), state, root, space, &items)
    };
    {
        let cache = &mut state.inline_layout.formatted;
        if let Some(entry) = cache
            .entries
            .get_mut(&index)
            .filter(|entry| !entry.beside_floats && entry.key == key)
        {
            entry.input_revision = input_revision;
            return &state.inline_layout.formatted.entries[&index];
        }
    }
    let twin = [Slot::MaxContent, Slot::Measured, Slot::LaidOut]
        .into_iter()
        .filter(|&other| other != slot)
        .find_map(|other| {
            state
                .inline_layout
                .formatted
                .entries
                .get(&(root, run_index, other))
                .filter(|entry| !entry.beside_floats && entry.key == key)
        })
        .map(|entry| (entry.formatted.clone(), entry.revision));
    match twin {
        Some((formatted, revision)) => insert(state, index, key, input_revision, false, formatted, Some(revision)),
        None => {
            let formatted = {
                let views = UIWorldViews::new(world);
                format::format_context(views.tree(state), state, root, space, items, font_system)
            };
            insert(state, index, key, input_revision, false, formatted, None)
        }
    }
}

fn boxes_match(view: UITreeView<'_, '_>, state: &MountedUIInstance, entry: &Entry, items: &[InlineItem]) -> bool {
    let mut boxes = entry.key.boxes.iter();
    items.iter().all(|item| match item {
        InlineItem::Box {
            node,
            pseudo,
            size,
            baseline,
            ..
        } => boxes.next().is_some_and(|key| {
            let style = super::edges::item_style(view, state, *node, *pseudo);
            let baseline = super::edges::box_baseline_in_border_box(style, size[1], *baseline);
            key.node == *node
                && key.pseudo == *pseudo
                && key.size == size.map(f32::to_bits)
                && key.baseline == baseline.to_bits()
        }),
        _ => true,
    }) && boxes.next().is_none()
}

pub(super) fn break_width(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    root: Entity,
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
                && boxes_match(view, state, entry, items)
        })
        .map_or(width, |entry| {
            f32::from_bits(entry.key.width) + f32::from_bits(entry.key.slack)
        })
}

fn insert(
    state: &mut MountedUIInstance,
    index: (Entity, usize, Slot),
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
