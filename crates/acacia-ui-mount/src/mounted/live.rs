//! Live-node access capabilities and paint borrow splits over a mounted document.

use std::collections::HashMap;
use std::marker::PhantomData;

use acacia_ui_api::{UIElementId, UIStateId};
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::UIDynamicSourceId;
use acacia_ui_style::{ComputedStyle, PseudoElement, PseudoState};
use acacia_ui_text::{ShapedText, TextFieldState};

use super::collection::{PooledCopy, ProjectedItem};
use super::compiled::UIItemTemplate;
use super::generated::GeneratedBoxes;
use super::{MountedDom, MountedNode, MountedSelection, MountedUIInstance, UIHandleRefusal, VectorImageSource};
use crate::canvas_state::{InlineLayoutState, TextMeasureKey};
use crate::dom::DomNode;
use crate::geometry_cache::GeometryCache;
use crate::presentation::DrawList;
use crate::systems::controls::select::SelectInteraction;

/// Borrowed capability for one live mounted node.
///
/// The shared form borrows a [`MountedDom`] and reads node topology and mounted
/// state. The exclusive form borrows `&mut MountedUIInstance` and exposes node
/// mutations. Constructors and fields are private to `mounted` so passes outside
/// `mounted` only ever hold capabilities for live slots.
pub struct LiveNode<'a, A = MountedDom<'a>> {
    access: A,
    index: u32,
    _marker: PhantomData<&'a ()>,
}

/// Borrow split for painting a mounted instance while updating its geometry cache.
pub struct MountedPaint<'a> {
    pub view: MountedDom<'a>,
    pub layout_tree: &'a LayoutTree,
    pub inline_layout: &'a InlineLayoutState,
    pub shaped_text: &'a HashMap<u32, ShapedText>,
    pub shaped_text_keys: &'a HashMap<u32, TextMeasureKey>,
    pub geometry_cache: &'a mut GeometryCache,
    pub compositor_opacity: &'a HashMap<u32, f32>,
    pub generated: &'a GeneratedBoxes,
}

/// Set `child`'s parent link, enforcing topological slot order (`parent < child`).
///
/// Every pass that walks live nodes in ascending slot order relies on parents
/// preceding their children. This is the sole writer of `DomNode::parent` inside
/// `mounted`.
pub(super) fn set_parent(nodes: &mut [DomNode], child: u32, parent: Option<u32>) {
    if let Some(parent) = parent {
        assert!(
            parent < child,
            "mounted DOM parent slot {parent} must precede child slot {child} (node count: {})",
            nodes.len(),
        );
    }
    nodes[child as usize].parent = parent;
}

impl<'a, A> LiveNode<'a, A> {
    /// Arena slot index of this live node.
    pub fn index(&self) -> u32 {
        self.index
    }
}

impl<'a> LiveNode<'a, MountedDom<'a>> {
    pub(super) fn shared(access: MountedDom<'a>, index: u32) -> Self {
        Self {
            access,
            index,
            _marker: PhantomData,
        }
    }

    /// Authored DOM node at this slot.
    pub fn node(&self) -> &'a DomNode {
        &self.access.dom.nodes[self.index as usize]
    }

    /// Mounted state at this slot.
    pub fn state(&self) -> &'a MountedNode {
        &self.access.nodes[self.index as usize]
    }

    /// Resolved computed style at this slot.
    pub fn style(&self) -> &'a ComputedStyle {
        &self.access.nodes[self.index as usize].computed_style
    }

    /// Parent slot index, when this node is not the root.
    pub fn parent(&self) -> Option<u32> {
        self.access.dom.nodes[self.index as usize].parent
    }
}

impl<'a> LiveNode<'a, &'a mut MountedUIInstance> {
    pub(super) fn exclusive(access: &'a mut MountedUIInstance, index: u32) -> Self {
        Self {
            access,
            index,
            _marker: PhantomData,
        }
    }

    /// Shared capability reborrowed from this exclusive capability.
    pub fn as_ref(&self) -> LiveNode<'_> {
        LiveNode::shared(MountedDom::of(self.access), self.index)
    }

    /// Shared read view of the owning mounted instance.
    pub fn view(&self) -> MountedDom<'_> {
        MountedDom::of(self.access)
    }

    /// Authored DOM node at this slot.
    pub fn node(&self) -> &DomNode {
        &self.access.dom.nodes[self.index as usize]
    }

    /// Mounted state at this slot.
    pub fn state(&self) -> &MountedNode {
        &self.access.nodes[self.index as usize]
    }

    /// Resolved computed style at this slot.
    pub fn style(&self) -> &ComputedStyle {
        &self.access.nodes[self.index as usize].computed_style
    }

    /// Parent slot index, when this node is not the root.
    pub fn parent(&self) -> Option<u32> {
        self.access.dom.nodes[self.index as usize].parent
    }

    pub(crate) fn state_mut(&mut self) -> &mut MountedNode {
        &mut self.access.nodes[self.index as usize]
    }

    pub(crate) fn mark_local(&mut self, flags: DirtyFlags) {
        self.access.nodes[self.index as usize].mark(flags);
    }

    /// Mark what one change costs, propagating layout to ancestors and style to descendants.
    pub fn mark_dirty(&mut self, flags: DirtyFlags) {
        self.access.mark_dirty_slot(self.index, flags);
    }

    /// Clear `flags` on this node.
    pub fn clear_dirty(&mut self, flags: DirtyFlags) {
        self.access.nodes[self.index as usize].dirty.remove(flags);
    }

    /// Replace this node's interaction flags and notify relational selector readers.
    pub fn set_pseudo_state(&mut self, state: PseudoState) {
        let current = &mut self.access.nodes[self.index as usize].pseudo_state;
        if *current != state {
            *current = state;
            self.access.structural_readers.changed_interaction(self.index);
        }
    }

    /// Mutable native `<select>` interaction state for this node.
    pub fn select_mut(&mut self) -> &mut SelectInteraction {
        &mut self.access.nodes[self.index as usize].select
    }

    /// Mutable script `<canvas>` draw list for this node, when one is attached.
    pub fn draw_list_mut(&mut self) -> Option<&mut DrawList> {
        self.access.nodes[self.index as usize].draw_list.as_deref_mut()
    }

    /// Replace this `<img>`'s resolved vector drawing, dirtying paint and evicting cached geometry.
    pub fn set_vector_image(&mut self, image: Option<VectorImageSource>) {
        self.access.nodes[self.index as usize].vector_image = image.map(Box::new);
        self.access.nodes[self.index as usize].mark(DirtyFlags::PAINT_DIRTY);
        self.access.geometry_cache.remove(self.index);
    }

    /// Attach or clear the dynamic image source this element draws, reporting whether it changed.
    pub fn set_dynamic_image(&mut self, source: Option<UIDynamicSourceId>) -> bool {
        self.access.set_dynamic_image_slot(self.index, source)
    }

    /// Attach or clear the replaced image source this element draws, reporting whether it changed.
    pub fn set_image_source(&mut self, source: Option<acacia_ui_paint::UIImageSource>) -> bool {
        self.access.set_image_source_slot(self.index, source)
    }

    /// Write or clear an element's runtime display text override directly.
    pub fn set_runtime_text(&mut self, text: Option<&str>) -> bool {
        self.access.set_runtime_text_slot(self.index, text)
    }

    /// Show a glyph (asset key and alt text) in this prompt's image child, or hide the child when there is none, and
    /// say whether the child is shown.
    pub(crate) fn set_prompt_glyph(&mut self, glyph: Option<(&str, &str)>) -> bool {
        self.access.sync_prompt_image(self.index, glyph)
    }

    /// Open or close the runtime visibility gate on this node, reporting whether it changed.
    pub fn set_visible(&mut self, visible: bool) -> bool {
        self.access.set_visible_slot(self.index, visible)
    }

    /// Write one runtime attribute value onto this element, reporting whether it changed.
    pub fn set_value(&mut self, name: &str, value: &str) -> bool {
        self.access.set_value_slot(self.index, name, value)
    }

    /// Take one attribute away from this element, reporting whether it changed.
    /// The attribute reads as absent afterward, even where the document wrote it.
    pub fn remove_value(&mut self, name: &str) -> bool {
        self.access.clear_value_slot(self.index, name)
    }

    /// Replace the text of this element's writable text slot, reporting whether it changed.
    pub fn write_text(&mut self, value: &str) -> Result<bool, UIHandleRefusal> {
        self.access.write_text_slot(self.index, value)
    }

    /// Add or remove one class on this element, reporting whether it changed.
    pub fn write_class(&mut self, class_name: &str, enabled: bool) -> bool {
        self.access.write_class_slot(self.index, class_name, enabled)
    }

    /// Set or clear one custom presentation state on this element, reporting whether it changed.
    pub fn write_custom_state(&mut self, state: UIStateId, enabled: bool) -> bool {
        self.access.write_custom_state_slot(self.index, state, enabled)
    }

    /// Replace what this element has selected, reporting whether it changed.
    pub fn set_selection(&mut self, selection: MountedSelection) -> bool {
        self.access.set_selection_slot(self.index, selection)
    }

    /// Editable control state for this node, opening a fresh entry when absent.
    pub fn text_field_mut(&mut self) -> &mut TextFieldState {
        self.access.text_fields.entry(self.index).or_default()
    }

    /// Reconcile the derived `::before`/`::after` box at `slot` for this element.
    pub fn reconcile_generated_box(&mut self, slot: PseudoElement, style: Option<ComputedStyle>) -> bool {
        self.access.reconcile_generated_box_slot(self.index, slot, style)
    }

    /// Reattach a pooled copy under this live view node, verifying mount, view,
    /// and template identity before restoring topology, liveness, and fresh
    /// dirty state.
    pub(super) fn reuse_copy(
        self,
        copy: PooledCopy,
        view: usize,
        template_id: u32,
        template: &UIItemTemplate,
    ) -> ProjectedItem {
        assert_eq!(
            copy.mount, self.access.slot_base,
            "pooled copy belongs to mount {}, not {}",
            copy.mount, self.access.slot_base,
        );
        assert_eq!(
            copy.view, view,
            "pooled copy belongs to collection view {}, not {view}",
            copy.view,
        );
        assert_eq!(
            copy.template, template_id,
            "pooled copy belongs to template {}, not {template_id}",
            copy.template,
        );
        assert_eq!(
            copy.length,
            template.dom.nodes.len() as u32,
            "pooled copy length {} does not match template length {}",
            copy.length,
            template.dom.nodes.len(),
        );

        let base = copy.root - template.dom.root;
        for (offset, tpl_node) in template.dom.nodes.iter().enumerate() {
            let slot = base + offset as u32;
            let parent = tpl_node.parent.map(|parent| parent + base);
            let mut children = tpl_node.children.clone();
            for child in &mut children {
                *child += base;
            }
            self.access.dom.nodes[slot as usize].children = children;
            set_parent(&mut self.access.dom.nodes, slot, parent);
        }
        set_parent(&mut self.access.dom.nodes, copy.root, Some(self.index));
        self.access.live.set_range(copy.root, copy.length, true);

        let stale_scaffold = copy.scaffold_epoch != self.access.scaffold_epoch;
        for node in copy.root..copy.root + copy.length {
            let entry = &mut self.access.nodes[node as usize];
            if stale_scaffold {
                entry.taffy_node = None;
            }
            entry.visible = true;
            entry.styled = false;
            entry.dirty = DirtyFlags::all();
        }

        let doc_root = self.access.dom.root;
        let mut restored_hints = false;
        for (owner, hint) in copy.hints {
            assert!(
                owner < hint,
                "UI tooltip owner slot {owner} must precede hint slot {hint}",
            );
            set_parent(&mut self.access.dom.nodes, hint, Some(doc_root));
            if !self.access.dom.nodes[doc_root as usize].children.contains(&hint) {
                self.access.dom.nodes[doc_root as usize].children.push(hint);
            }
            self.access.live.set(hint, true);
            let entry = &mut self.access.nodes[hint as usize];
            if stale_scaffold {
                entry.taffy_node = None;
            }
            entry.tooltip_owner = Some(owner);
            entry.visible = false;
            entry.styled = false;
            entry.dirty = DirtyFlags::all();
            self.access.nodes[owner as usize].tooltip_node = Some(hint);
            restored_hints = true;
        }
        if restored_hints && self.access.nodes[doc_root as usize].taffy_node.is_some() {
            self.access.queue_layout_subtree(doc_root);
        }

        for (owner, summary) in copy.default_summaries {
            assert!(
                owner < summary,
                "UI details slot {owner} must precede default summary slot {summary}",
            );
            set_parent(&mut self.access.dom.nodes, summary, Some(owner));
            if !self.access.dom.nodes[owner as usize].children.contains(&summary) {
                self.access.dom.nodes[owner as usize].children.insert(0, summary);
            }
            self.access.live.set(summary, true);
            let entry = &mut self.access.nodes[summary as usize];
            if stale_scaffold {
                entry.taffy_node = None;
            }
            entry.default_summary_owner = Some(owner);
            entry.text = Some(super::default_summary::DEFAULT_SUMMARY_TEXT.to_owned());
            entry.visible = true;
            entry.styled = false;
            entry.dirty = DirtyFlags::all();
            self.access.nodes[owner as usize].default_summary = Some(summary);
        }

        for node in copy.root..copy.root + copy.length {
            if crate::systems::controls::select::is_select(self.access.view(), node) {
                crate::systems::controls::select::initialize_one(self.access, node);
            }
            crate::systems::controls::picker::initialize_one(self.access, node);
            self.access.refresh_svg_shape_path(node);
            self.access.sync_tooltip_node(node);
            self.access.sync_default_summary(node);
        }

        ProjectedItem {
            generation: copy.generation,
            root: copy.root,
            length: copy.length,
            bound: vec![None; template.bindings.len()],
        }
    }
}

impl<'a> MountedDom<'a> {
    pub(crate) fn is_live(self, index: u32) -> bool {
        self.live.is_live(index)
    }

    pub(crate) fn next_live_index(self, from: u32) -> Option<u32> {
        self.live.next_live_index(from)
    }

    /// Live node capability for `index`, or `None` when the slot is out of range or parked.
    pub fn live_node(self, index: u32) -> Option<LiveNode<'a>> {
        self.is_live(index).then(|| LiveNode::shared(self, index))
    }

    /// Every live node in ascending slot order.
    pub fn live_nodes(self) -> impl Iterator<Item = LiveNode<'a>> + 'a {
        let mut cursor = 0u32;
        std::iter::from_fn(move || {
            let next = self.next_live_index(cursor)?;
            cursor = next + 1;
            Some(LiveNode::shared(self, next))
        })
    }

    /// Direct element children of `parent`, in authored order.
    pub fn element_children(self, parent: u32) -> impl Iterator<Item = u32> + 'a {
        self.dom.element_children(parent)
    }

    /// Direct text-node children of `parent`, in authored order.
    pub fn direct_text_nodes(self, parent: u32) -> impl Iterator<Item = u32> + 'a {
        self.dom.direct_text_nodes(parent)
    }
}

impl MountedUIInstance {
    pub(crate) fn is_live(&self, index: u32) -> bool {
        self.live.is_live(index)
    }

    pub(crate) fn next_live_index(&self, from: u32) -> Option<u32> {
        self.live.next_live_index(from)
    }

    /// Every live node in ascending slot order.
    pub fn live_nodes(&self) -> impl Iterator<Item = LiveNode<'_>> + '_ {
        self.view().live_nodes()
    }

    /// Exclusive capability for one live node, or `None` when out of range or parked.
    pub fn live_node_mut(&mut self, index: u32) -> Option<LiveNode<'_, &mut MountedUIInstance>> {
        self.is_live(index).then(|| LiveNode::exclusive(self, index))
    }

    /// Resolve `id` to an exclusive live-node capability, or explain why it cannot.
    pub fn resolve_live_node_mut(
        &mut self,
        id: UIElementId,
    ) -> Result<LiveNode<'_, &mut MountedUIInstance>, UIHandleRefusal> {
        let index = self.resolve(id)?;
        self.live_node_mut(index).ok_or(UIHandleRefusal::Stale)
    }

    /// Visit every live node in ascending slot order with an exclusive capability.
    pub fn for_each_live_node_mut(&mut self, mut visit: impl for<'a> FnMut(LiveNode<'a, &'a mut MountedUIInstance>)) {
        let mut cursor = 0u32;
        while let Some(index) = self.next_live_index(cursor) {
            visit(LiveNode::exclusive(self, index));
            cursor = index + 1;
        }
    }

    /// Borrow the read-only paint inputs alongside the mutable geometry cache.
    pub fn paint_view(&mut self) -> MountedPaint<'_> {
        MountedPaint {
            view: MountedDom {
                dom: &self.dom,
                nodes: &self.nodes,
                live: self.live.view(),
                visual_order: &self.visual_order,
                popups: &self.popups,
                text_fields: &self.text_fields,
                parts: &self.parts,
                fonts: &self.font_metrics,
                device_ratio: self.device_ratio,
            },
            layout_tree: &self.layout_tree,
            inline_layout: &self.inline_layout,
            shaped_text: &self.shaped_text,
            shaped_text_keys: &self.shaped_text_keys,
            geometry_cache: &mut self.geometry_cache,
            compositor_opacity: &self.compositor_opacity,
            generated: &self.generated,
        }
    }

    /// Borrow the read-only tree view alongside the mutable layout tree and measure cache.
    pub(crate) fn layout_measure_split_mut(
        &mut self,
    ) -> (
        MountedDom<'_>,
        &mut LayoutTree,
        &mut HashMap<TextMeasureKey, ShapedText>,
        &GeneratedBoxes,
    ) {
        let view = MountedDom {
            dom: &self.dom,
            nodes: &self.nodes,
            live: self.live.view(),
            visual_order: &self.visual_order,
            popups: &self.popups,
            text_fields: &self.text_fields,
            parts: &self.parts,
            fonts: &self.font_metrics,
            device_ratio: self.device_ratio,
        };
        (view, &mut self.layout_tree, &mut self.measure_cache, &self.generated)
    }
}
