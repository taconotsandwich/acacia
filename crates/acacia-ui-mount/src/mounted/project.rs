//! Projecting a collection's records through an item template.
//!
//! The engine owns the recycling. A record is projected through one copy of
//! the template, a copy is kept by the record that holds it for as long as the
//! record is there, and a copy a record left behind is taken again by the next
//! record that needs one rather than being torn down. Copies are appended to
//! the instance's own tree. A surviving key keeps its identity; releasing a
//! copy advances its generation before another record can occupy it.
//!
//! Nothing here decides whether a change is allowed. A projection runs after a
//! write was accepted, and it runs in the same call, so there is no interval in
//! which a collection holds records the tree is not showing.

use std::sync::Arc;

use crate::mounted::compiled::{UIItemBinding, UIItemTemplate, UITextSlot};
use acacia_ui_api::{UICollectionId, UIPropertyId};
use acacia_ui_core::compiled::collection::CompiledListLayout;
use acacia_ui_core::dom::DomNode;
use acacia_ui_core::{CompiledBindingTarget, CompiledItemSource};
use acacia_ui_layout::{DirtyFlags, LayoutTree, VisualOrder};
use acacia_ui_style::{
    ComputedStyle, ContainIntrinsicBlockSize, ContainerBox, Declaration, DomAccess, LengthPercentageAuto,
    MediaEnvironment, PseudoState, QueryContainers, StyleContext, StyleResolver,
};

use super::collection::{ProjectedItem, UICollectionRecord, UIProjection};
use super::{MountedDom, MountedNode, MountedUIInstance, UISelectionKey};
use crate::presentation::UIBindingValue;
use crate::presentation::binding::drive;

/// Geometry already measured by the source world of a presentation snapshot.
pub struct ProjectionGeometry {
    pub viewport: [f32; 2],
    pub gap: f32,
    pub origin: f32,
}
use crate::systems::inline_layout::build_inline_layout_state;

impl MountedUIInstance {
    /// The writable text slot of `element`, whether it is a node the document
    /// holds or one a projection made.
    ///
    /// A projected element's slot is its template's, moved onto the copy: the
    /// copy is the template's tree with every index shifted by where the copy
    /// starts, so the slot moves the same way.
    pub(crate) fn text_slot_of(&self, element: u32) -> Option<UITextSlot> {
        if let Some(slot) = self.text_slot(element) {
            return Some(slot);
        }
        let (view, item) = self.projected_item(element)?;
        let template = self.item_template(self.collection_views[view].template)?;
        let root = self.collections.projection(view)?.mounted[item].1.root;
        let slot = template.text_slot(element - root)?;
        Some(UITextSlot {
            element,
            text: slot.text.map(|text| text + root),
        })
    }

    /// Which view's copy `node` belongs to, and which copy of it, or `None`
    /// when `node` is a node the document holds.
    pub fn projected_item(&self, node: u32) -> Option<(usize, usize)> {
        if (node as usize) < self.authored_children.len() {
            return None;
        }
        for view in 0..self.collection_views.len() {
            let Some(projection) = self.collections.projection(view) else {
                continue;
            };
            if let Some(item) = projection.mounted.iter().position(|(_, item)| item.holds(node)) {
                return Some((view, item));
            }
        }
        None
    }

    /// Project what the collection `collection` now holds into every view of
    /// it, reporting whether anything the canvas shows changed.
    pub(crate) fn project_collection(&mut self, collection: UICollectionId) -> bool {
        let views = Arc::clone(&self.collection_views);
        let templates = Arc::clone(&self.item_templates);
        let records = views.iter().any(|view| view.collection == collection).then(|| {
            self.collections
                .get(collection)
                .map(|state| state.records.clone())
                .unwrap_or_default()
        });
        let Some(records) = records else {
            return false;
        };
        let topology_changes = views
            .iter()
            .enumerate()
            .filter(|(_, view)| view.collection == collection)
            .any(|(index, _)| {
                self.collections.projection(index).is_some_and(|projection| {
                    projection
                        .mounted
                        .iter()
                        .map(|(key, _)| key)
                        .ne(records.iter().map(|record| &record.key))
                })
            });
        if topology_changes && self.pending_scroll_anchors.is_none() {
            self.pending_scroll_anchors = Some(crate::systems::scroll::anchor::capture(self));
        }
        let mut moved = false;
        let mut wrote = false;
        for (index, view) in views.iter().enumerate() {
            if view.collection != collection {
                continue;
            }
            let Some(template) = templates.get(view.template as usize) else {
                continue;
            };
            let (attached, driven) = self.project_view(index, view.element, template, &records, None);
            moved |= attached;
            wrote |= driven;
        }
        moved || wrote
    }

    /// Project `records` into the view at `index`, reporting whether the tree
    /// changed shape and whether any binding wrote.
    pub(crate) fn project_view(
        &mut self,
        index: usize,
        element: u32,
        template: &UIItemTemplate,
        records: &[UICollectionRecord],
        geometry: Option<ProjectionGeometry>,
    ) -> (bool, bool) {
        self.remember_collection_focus();
        let previous_focus = self.focused_node.map(|node| crate::UIActionSource::new(self, node));
        let layout = self.virtual_list_layout(index, element);
        let Some(slot) = self.collections.projection_mut(index) else {
            return (false, false);
        };
        let mut projection = std::mem::take(slot);
        if projection
            .selection_anchor
            .as_ref()
            .is_some_and(|key| !records.iter().any(|record| &record.key == key))
        {
            projection.selection_anchor = None;
        }
        let tree = self.view().node(element).tag == "acacia-tree-view";
        let branches: Vec<_> = records.iter().filter_map(|record| record.parent.clone()).collect();
        projection
            .expanded
            .retain(|key| records.iter().any(|record| &record.key == key) && branches.contains(key));
        let logical = if tree {
            super::tree::order(records, &projection.expanded)
        } else {
            super::table::order(records, projection.sort)
        };
        let source = records;
        let records: Vec<_> = logical.iter().map(|&(index, _)| records[index].clone()).collect();
        let previous_offsets = projection.rows.offsets.clone();
        let indices = if let Some(layout) = layout {
            let node = &self.nodes[element as usize];
            let viewport = node
                .taffy_node
                .map(|id| {
                    let layout = self.layout_tree.layout(id);
                    [layout.width, layout.height]
                })
                .unwrap_or([0.0, 0.0]);
            let gap = node.computed_style.row_gap.resolve(viewport[1]).max(0.0);
            let origin = self
                .tables
                .iter()
                .find(|table| table.view == element)
                .and_then(|table| {
                    let header = self
                        .dom
                        .nodes
                        .get(table.header as usize)
                        .and_then(|node| node.parent)
                        .filter(|&parent| self.dom.nodes[parent as usize].tag == "thead")
                        .unwrap_or(table.header);
                    self.nodes[header as usize].taffy_node
                })
                .map(|header| self.layout_tree.layout(header).height + gap)
                .unwrap_or(0.0);
            let geometry = geometry.unwrap_or(ProjectionGeometry { viewport, gap, origin });
            projection.rows.block_end = node.taffy_node.map_or(0.0, |id| self.layout_tree.trailing_inset(id).1);
            let offset = projection
                .rows
                .sync(&records, source, layout, node.scroll_offset[1], geometry);
            if self.nodes[element as usize].scroll_offset[1] != offset {
                self.placements.invalidate(element);
            }
            self.nodes[element as usize].scroll_offset[1] = offset;
            let extent = Some(projection.rows.total());
            if self.nodes[element as usize].virtual_extent != extent {
                self.nodes[element as usize].virtual_extent = extent;
                crate::systems::scroll::invalidate_extents(self);
            }
            projection.rows.indices.clone()
        } else {
            (0..records.len()).collect()
        };
        let visible: Vec<_> = indices.iter().map(|&index| records[index].clone()).collect();
        let geometry_changed = previous_offsets != projection.rows.offsets;
        if geometry_changed {
            self.nodes[element as usize].mark(DirtyFlags::LAYOUT_DIRTY);
        }
        let records = visible.as_slice();
        let template_id = self.collection_views[index].template;
        let reassigned = projection
            .mounted
            .iter()
            .map(|(key, _)| key)
            .ne(records.iter().map(|record| &record.key));
        // Put the projection back while closing popups and ending interactions
        // for outgoing rows so their old element identities still resolve.
        let outgoing_ranges: Vec<(u32, u32)> = projection
            .mounted
            .iter()
            .filter(|(key, _)| !records.iter().any(|record| &record.key == key))
            .map(|(_, item)| (item.root, item.length))
            .collect();
        if let Some(slot) = self.collections.projection_mut(index) {
            *slot = projection;
        }
        for (root, length) in outgoing_ranges {
            self.end_item_interactions(root, length);
        }
        let mut projection = std::mem::take(
            self.collections
                .projection_mut(index)
                .expect("checked collection projection"),
        );
        self.assign(index, element, template_id, &mut projection, template, records);
        for ((_, item), &index) in projection.mounted.iter().zip(&indices) {
            let node = &mut self.nodes[item.root as usize];
            node.item_depth = tree.then_some(logical[index].1);
            node.item_expanded = node
                .item_key
                .as_ref()
                .filter(|key| tree && branches.contains(key))
                .map(|key| projection.expanded.contains(key));
        }
        let moved = self.attach(element, &projection) || reassigned;
        if let Some(slot) = self.collections.projection_mut(index) {
            *slot = projection;
        }
        self.refresh_collection_selection(element);
        self.restore_collection_focus(index);
        self.record_collection_focus(previous_focus);
        let wrote = self.write_items(index, template, records, &indices);
        if moved {
            self.mark_dirty_slot(element, DirtyFlags::LAYOUT_DIRTY);
            self.queue_layout_subtree(element);
        }
        (moved, wrote || geometry_changed)
    }

    /// Decide which copy each record is projected through.
    ///
    /// A surviving key keeps its copy. Within one reconcile call, outgoing
    /// copies pair directly with incoming records (new generation, fresh dirty
    /// nodes, `styled = false`, retaining shapes whose final inputs still
    /// match). Unpaired incoming records take from the view's pool through
    /// `LiveNode::reuse_copy` or materialize a fresh copy; unpaired outgoing
    /// copies are parked into the pool with all derived state dropped.
    fn assign(
        &mut self,
        view: usize,
        element: u32,
        template_id: u32,
        projection: &mut UIProjection,
        template: &UIItemTemplate,
        records: &[UICollectionRecord],
    ) {
        let previous = std::mem::take(&mut projection.mounted);
        let mut survivors: Vec<Option<ProjectedItem>> = (0..records.len()).map(|_| None).collect();
        let mut outgoing: Vec<ProjectedItem> = Vec::new();
        for (key, item) in previous {
            if let Some(pos) = records.iter().position(|record| record.key == key) {
                survivors[pos] = Some(item);
            } else {
                outgoing.push(item);
            }
        }
        let mut mounted = Vec::with_capacity(records.len());
        for (record, existing) in records.iter().zip(survivors) {
            let item = match existing {
                Some(item) => item,
                None => {
                    if let Some(mut item) = outgoing.pop() {
                        self.rebind_item(&mut item);
                        item
                    } else if let Some(pooled) = projection.pop_pooled() {
                        self.live_node_mut(element)
                            .expect("collection view must be live")
                            .reuse_copy(pooled, view, template_id, template)
                    } else {
                        let item = self.materialize(template);
                        for node in item.root..item.root + item.length {
                            if crate::systems::controls::select::is_select(self.view(), node) {
                                crate::systems::controls::select::initialize_one(self, node);
                            }
                            crate::systems::controls::picker::initialize_one(self, node);
                            self.sync_default_summary(node);
                        }
                        item
                    }
                }
            };
            self.nodes[item.root as usize].item_key = Some(record.key.clone());
            mounted.push((record.key.clone(), item));
        }
        for item in outgoing {
            let pooled = self.release_item(view, template_id, item);
            projection.push_pooled(pooled);
        }
        projection.mounted = mounted;
    }

    /// Append one copy of `template` to this instance's tree.
    ///
    /// The copy is the template's own tree with every index shifted to where
    /// it landed. Its root has no parent until the view takes it, which is
    /// also what a parked copy goes back to.
    fn materialize(&mut self, template: &UIItemTemplate) -> ProjectedItem {
        let base = self.dom.nodes.len() as u32;
        for (offset, node) in template.dom.nodes.iter().enumerate() {
            let mut copy = node.clone();
            let parent = copy.parent.map(|parent| parent + base);
            copy.parent = None;
            for child in &mut copy.children {
                *child += base;
            }
            self.dom.nodes.push(copy);
            super::live::set_parent(&mut self.dom.nodes, base + offset as u32, parent);
            self.nodes.push(MountedNode::new());
        }
        self.dom.any_on_events |= template.dom.any_on_events;
        self.dom.any_stop_events |= template.dom.any_stop_events;
        self.dom.any_capture_events |= template.dom.any_capture_events;
        self.dom.any_capture_stop_events |= template.dom.any_capture_stop_events;
        self.live.extend_live(template.dom.nodes.len());
        self.reserve_slots(self.dom.nodes.len());
        ProjectedItem {
            generation: self.generation,
            root: base + template.dom.root,
            length: template.dom.nodes.len() as u32,
            bound: vec![None; template.bindings.len()],
        }
    }

    /// Make the view's children be what it was authored with followed by the
    /// projected copies in record order, reporting whether that changed.
    fn attach(&mut self, element: u32, projection: &UIProjection) -> bool {
        let mut children = self.authored_children[element as usize].clone();
        for (_, item) in &projection.mounted {
            children.push(item.root);
        }
        children.extend(
            self.dom.nodes[element as usize]
                .children
                .iter()
                .copied()
                .filter(|&child| {
                    self.nodes[child as usize].tooltip_owner.is_some() || self.nodes[child as usize].in_picker
                }),
        );
        if self.dom.nodes[element as usize].children == children {
            return false;
        }
        for &child in &children {
            if self.dom.nodes[child as usize].parent != Some(element) {
                self.structural_readers.parent_changed(child);
            }
            super::live::set_parent(&mut self.dom.nodes, child, Some(element));
        }
        self.dom.nodes[element as usize].children = children.clone();
        self.text_changed(element);
        for child in children {
            let mut stack = vec![child];
            while let Some(node) = stack.pop() {
                self.refresh_svg_shape_path(node);
                self.sync_tooltip_node(node);
                self.sync_default_summary(node);
                stack.extend_from_slice(&self.dom.nodes[node as usize].children);
            }
        }
        true
    }

    /// Drive every binding of every projected copy, reporting whether any of
    /// them changed what its element shows.
    fn write_items(
        &mut self,
        view: usize,
        template: &UIItemTemplate,
        records: &[UICollectionRecord],
        indices: &[usize],
    ) -> bool {
        let mut wrote = false;
        for (position, record) in records.iter().enumerate() {
            let projection = self.collections.projection(view).expect("compiled collection view");
            let Some((_, item)) = projection.mounted.get(position) else {
                continue;
            };
            let root = item.root;
            for (index, binding) in template.bindings.iter().enumerate() {
                let Some(value) = item_value(binding, record, indices[position]) else {
                    continue;
                };
                let previous = self
                    .collections
                    .projection(view)
                    .expect("compiled collection view")
                    .mounted[position]
                    .1
                    .bound[index]
                    .clone();
                if previous.as_ref() == Some(&value) {
                    continue;
                }
                let driven = if binding.inverted {
                    crate::presentation::binding::invert_boolean(&value)
                } else {
                    value.clone()
                };
                wrote |= drive(self, root + binding.element, binding.target, &driven, previous.as_ref());
                self.collections
                    .projection_mut(view)
                    .expect("compiled collection view")
                    .mounted[position]
                    .1
                    .bound[index] = Some(value);
            }
        }
        wrote
    }

    /// Rebuild derived layout after wholesale snapshot restoration. Ordinary
    /// collection edits retain their arena and reconcile affected child lists.
    pub fn rebuild_layout_scaffold(&mut self) {
        self.scaffold_epoch = self
            .scaffold_epoch
            .checked_add(1)
            .expect("UI layout scaffold epoch exhausted");
        self.pending_layout_structure.clear();
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::Scaffold);
        crate::systems::scroll::invalidate_extents(self);
        for index in 0..self.collection_views.len() {
            if let Some(projection) = self.collections.projection_mut(index) {
                projection.rows.spacer = None;
            }
        }
        self.generated.clear();
        self.layout_tree = LayoutTree::new();
        self.placements = Default::default();
        self.structural_readers = Default::default();
        let mut cursor = 0u32;
        while let Some(idx) = self.live.next_live_index(cursor) {
            cursor = idx + 1;
            let index = idx as usize;
            let is_replaced = crate::systems::layout::replaced::is_replaced_node(self.view(), idx);
            let fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(&self.nodes[index].computed_style);
            let top_layer = self.popups.is_open(idx);
            let mut style =
                acacia_ui_layout::computed_to_taffy_for_element(&self.nodes[index].computed_style, is_replaced);
            crate::systems::layout::replaced::center_button_content(&self.view().node(idx).tag, &mut style);
            #[cfg(any(test, feature = "test-support"))]
            crate::test_support::record(crate::test_support::Work::LayoutNode(idx));
            let node = self.layout_tree.add_node(style, idx);
            self.layout_tree.set_establishes_fixed_containing_block(node, fixed_cb);
            self.layout_tree.set_top_layer(node, top_layer);
            self.nodes[index].taffy_node = Some(node);
        }
        let root = self.dom.root;
        if let Some(node) = self.nodes[root as usize].taffy_node {
            self.layout_tree.set_root(node);
        }
        self.visual_order = VisualOrder::default();
        self.inline_layout = build_inline_layout_state(
            MountedDom {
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
            &mut self.layout_tree,
        );
        self.measure_cache.clear();
        self.shaped_text.clear();
        self.shaped_text_keys.clear();
        self.shaped_text_atlas_keys.clear();
        self.geometry_cache.clear();
        let mut cursor = 0u32;
        while let Some(idx) = self.live.next_live_index(cursor) {
            self.nodes[idx as usize].dirty = DirtyFlags::all();
            cursor = idx + 1;
        }
    }

    /// Resolve a virtual collection's row height or intrinsic block-size estimate
    /// from the item template root's CSS computed style.
    pub fn virtual_list_layout(&self, index: usize, element: u32) -> Option<CompiledListLayout> {
        let view = self.collection_views.get(index)?;
        let overscan = view.overscan?;
        let template = self.item_templates.get(view.template as usize)?;
        let root_node = template.dom.nodes.first()?;
        let parent_style = &self.nodes[element as usize].computed_style;
        let media = self.last_style_environment.unwrap_or_default();
        let mounted = self.view();
        let probe_idx = mounted.len() as u32;
        let containers = TemplateRootContainers {
            inner: crate::containers::Containers::stored(mounted),
            probe_idx,
            parent_idx: element,
        };
        let style_attr =
            (!root_node.inline_style.is_empty()).then(|| super::values::format_inline_style(&root_node.inline_style));
        let probe = TemplateRootDom {
            mounted,
            probe_idx,
            parent_idx: element,
            root: root_node,
            style_attr,
        };
        let (computed, _) = StyleResolver::resolve_with_diagnostics(
            &probe,
            probe_idx,
            Some(parent_style),
            &self.stylesheets,
            StyleContext {
                media,
                containers: &containers,
                fonts: &self.font_metrics,
            },
        );
        let bound_size_varies =
            self.row_root_size_reads_bound_property(template, root_node, parent_style, element, media, &computed);
        if !bound_size_varies
            && let LengthPercentageAuto::Px(height) = computed.height
            && height.is_finite()
            && height > 0.0
        {
            return Some(CompiledListLayout::Fixed { height, overscan });
        }
        let estimate = match computed.contain_intrinsic_block_size {
            ContainIntrinsicBlockSize::AutoLength(est) | ContainIntrinsicBlockSize::Length(est)
                if est.is_finite() && est > 0.0 =>
            {
                est
            }
            _ => match computed.height {
                LengthPercentageAuto::Px(height) if height.is_finite() && height > 0.0 => height,
                _ => 24.0,
            },
        };
        Some(CompiledListLayout::Variable { estimate, overscan })
    }

    fn row_root_size_reads_bound_property(
        &self,
        template: &UIItemTemplate,
        root_node: &DomNode,
        parent_style: &ComputedStyle,
        element: u32,
        media: MediaEnvironment,
        base: &ComputedStyle,
    ) -> bool {
        let bound_declarations: Vec<usize> = template
            .bindings
            .iter()
            .filter(|binding| binding.element == template.dom.root)
            .filter_map(|binding| match binding.target {
                CompiledBindingTarget::CustomProperty { declaration } => Some(declaration as usize),
                CompiledBindingTarget::Property(_) => None,
            })
            .collect();
        if bound_declarations.is_empty() {
            return false;
        }
        let reads_bound_custom = bound_declarations.iter().any(|&idx| {
            root_node
                .inline_style
                .get(idx)
                .and_then(|decl| decl.value.custom_property())
                .is_some_and(|name| base.custom_dependencies.reads(name))
        });
        let reads_style_attr = self.stylesheets.iter().any(|sheet| {
            sheet
                .rules
                .iter()
                .any(|rule| rule.selectors.iter().any(|selector| selector.reads_style_attribute()))
        });
        if !reads_bound_custom && !reads_style_attr {
            return false;
        }
        let mounted = self.view();
        let probe_idx = mounted.len() as u32;
        let containers = TemplateRootContainers {
            inner: crate::containers::Containers::stored(mounted),
            probe_idx,
            parent_idx: element,
        };
        let mut probed_root = root_node.clone();
        for sample in [0.0, 1.0, 1000.0] {
            let mut changed = false;
            for &decl_idx in &bound_declarations {
                if let Some(decl) = probed_root.inline_style.get_mut(decl_idx) {
                    changed |= decl.set_custom_property_number(sample);
                }
            }
            if !changed {
                continue;
            }
            let style_attr = Some(super::values::format_inline_style(&probed_root.inline_style));
            let probe = TemplateRootDom {
                mounted,
                probe_idx,
                parent_idx: element,
                root: &probed_root,
                style_attr,
            };
            let (alt, _) = StyleResolver::resolve_with_diagnostics(
                &probe,
                probe_idx,
                Some(parent_style),
                &self.stylesheets,
                StyleContext {
                    media,
                    containers: &containers,
                    fonts: &self.font_metrics,
                },
            );
            if alt.height != base.height
                || alt.min_height != base.min_height
                || alt.max_height != base.max_height
                || alt.padding.top != base.padding.top
                || alt.padding.bottom != base.padding.bottom
                || alt.border_width.top != base.border_width.top
                || alt.border_width.bottom != base.border_width.bottom
            {
                return true;
            }
        }
        false
    }
}

struct TemplateRootDom<'a> {
    mounted: super::MountedDom<'a>,
    probe_idx: u32,
    parent_idx: u32,
    root: &'a DomNode,
    style_attr: Option<String>,
}

impl DomAccess for TemplateRootDom<'_> {
    fn tag(&self, idx: u32) -> &str {
        if idx == self.probe_idx {
            &self.root.tag
        } else {
            self.mounted.tag(idx)
        }
    }

    fn id(&self, idx: u32) -> Option<&str> {
        if idx == self.probe_idx {
            self.root.id.as_deref()
        } else {
            self.mounted.id(idx)
        }
    }

    fn classes(&self, idx: u32) -> &[String] {
        if idx == self.probe_idx {
            &self.root.classes
        } else {
            self.mounted.classes(idx)
        }
    }

    fn pseudo_state(&self, idx: u32) -> PseudoState {
        if idx == self.probe_idx {
            PseudoState::empty()
        } else {
            self.mounted.pseudo_state(idx)
        }
    }

    fn parent_idx(&self, idx: u32) -> Option<u32> {
        if idx == self.probe_idx {
            Some(self.parent_idx)
        } else {
            self.mounted.parent_idx(idx)
        }
    }

    fn child_count(&self, idx: u32) -> usize {
        if idx == self.probe_idx {
            self.root.children.len()
        } else {
            self.mounted.child_count(idx)
        }
    }

    fn child_at(&self, idx: u32, position: usize) -> Option<u32> {
        if idx == self.probe_idx {
            None
        } else {
            self.mounted.child_at(idx, position)
        }
    }

    fn attribute(&self, idx: u32, name: &str) -> Option<&str> {
        if idx == self.probe_idx {
            if name.eq_ignore_ascii_case("style") {
                return self.style_attr.as_deref().or_else(|| self.root.attribute(name));
            }
            self.root.attribute(name)
        } else {
            self.mounted.attribute(idx, name)
        }
    }

    fn authored_attribute(&self, idx: u32, name: &str) -> Option<&str> {
        if idx == self.probe_idx {
            self.root.attribute(name)
        } else {
            self.mounted.authored_attribute(idx, name)
        }
    }

    fn inline_declarations(&self, idx: u32) -> &[Declaration] {
        if idx == self.probe_idx {
            &self.root.inline_style
        } else {
            self.mounted.inline_declarations(idx)
        }
    }

    fn is_checked(&self, idx: u32) -> bool {
        if idx == self.probe_idx {
            matches!(self.root.attribute("checked"), Some(v) if v != "false" && v != "mixed")
        } else {
            DomAccess::is_checked(&self.mounted, idx)
        }
    }

    fn is_disabled(&self, idx: u32) -> bool {
        acacia_ui_style::selector::is_control_disabled(
            self,
            idx,
            |dom, node| matches!(dom.attribute(node, "disabled"), Some(v) if v != "false"),
        )
    }

    fn is_enabled(&self, idx: u32) -> bool {
        acacia_ui_style::selector::is_control_enabled(self, idx)
    }

    fn is_read_write(&self, idx: u32) -> bool {
        if idx == self.probe_idx {
            acacia_ui_style::selector::is_control_read_write(self, idx, self.root.children.is_empty())
        } else {
            DomAccess::is_read_write(&self.mounted, idx)
        }
    }

    fn is_in_range(&self, idx: u32) -> bool {
        if idx == self.probe_idx {
            acacia_ui_style::selector::control_range_status(
                self.tag(idx),
                self.attribute(idx, "type"),
                self.attribute(idx, "min"),
                self.attribute(idx, "max"),
                self.attribute(idx, "value"),
            ) == Some(true)
        } else {
            DomAccess::is_in_range(&self.mounted, idx)
        }
    }

    fn is_out_of_range(&self, idx: u32) -> bool {
        if idx == self.probe_idx {
            acacia_ui_style::selector::control_range_status(
                self.tag(idx),
                self.attribute(idx, "type"),
                self.attribute(idx, "min"),
                self.attribute(idx, "max"),
                self.attribute(idx, "value"),
            ) == Some(false)
        } else {
            DomAccess::is_out_of_range(&self.mounted, idx)
        }
    }

    fn is_default(&self, idx: u32) -> bool {
        acacia_ui_style::selector::is_default_control(self, idx)
    }

    fn is_open(&self, idx: u32) -> bool {
        if idx == self.probe_idx {
            acacia_ui_style::selector::has_open_attribute(self, idx)
        } else {
            DomAccess::is_open(&self.mounted, idx)
        }
    }

    fn is_popover_open(&self, idx: u32) -> bool {
        if idx == self.probe_idx {
            false
        } else {
            DomAccess::is_popover_open(&self.mounted, idx)
        }
    }

    fn is_modal(&self, idx: u32) -> bool {
        if idx == self.probe_idx {
            false
        } else {
            DomAccess::is_modal(&self.mounted, idx)
        }
    }

    fn select_picker_owner(&self, idx: u32) -> Option<u32> {
        if idx == self.probe_idx {
            None
        } else {
            DomAccess::select_picker_owner(&self.mounted, idx)
        }
    }

    fn is_indeterminate(&self, idx: u32) -> bool {
        if idx == self.probe_idx {
            if self.root.tag == "progress" {
                self.root
                    .attribute("value")
                    .and_then(acacia_ui_controls::parse_value)
                    .is_none()
            } else {
                matches!(self.root.attribute("checked"), Some("mixed"))
            }
        } else {
            DomAccess::is_indeterminate(&self.mounted, idx)
        }
    }
}

struct TemplateRootContainers<'a> {
    inner: crate::containers::Containers<'a>,
    probe_idx: u32,
    parent_idx: u32,
}

impl QueryContainers for TemplateRootContainers<'_> {
    fn query_container(&self, element: u32, name: Option<&str>) -> Option<ContainerBox> {
        if element == self.probe_idx {
            self.inner.query_ancestor(Some(self.parent_idx), name)
        } else {
            self.inner.query_container(element, name)
        }
    }
}

/// What one binding of one projected copy carries for `record`.
///
/// A field is the value the record holds under it. A key and an index are
/// facts of the projection rather than of the record, and each is spelled the
/// way the target it drives reads it -- the compiler already refused every
/// other pairing.
fn item_value(binding: &UIItemBinding, record: &UICollectionRecord, position: usize) -> Option<UIBindingValue> {
    match binding.source {
        CompiledItemSource::Field(field) => record.field(field).cloned(),
        CompiledItemSource::Key => Some(match binding.target {
            CompiledBindingTarget::Property(UIPropertyId::SELECTED_KEY) => {
                UIBindingValue::CollectionKey(record.key.clone())
            }
            _ => UIBindingValue::text(key_text(&record.key)),
        }),
        CompiledItemSource::Index => Some(match binding.target {
            CompiledBindingTarget::Property(UIPropertyId::SELECTED_INDEX) => UIBindingValue::integer(position as i64),
            _ => UIBindingValue::text(position.to_string()),
        }),
    }
}

/// How a key reads as text.
fn key_text(key: &UISelectionKey) -> String {
    match key {
        UISelectionKey::Integer(number) => number.to_string(),
        UISelectionKey::Text(text) => text.clone(),
    }
}
