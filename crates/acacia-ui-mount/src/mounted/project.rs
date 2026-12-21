//! Projecting a collection's records through an item template.
//!
//! Each visible record is materialized as a live ECS element/text subtree under
//! the collection view entity. A surviving key keeps its entities; records
//! leaving the mounted window have their interactions ended and their ECS
//! subtrees despawned.
//!
//! Nothing here decides whether a change is allowed. A projection runs after a
//! write was accepted, and it runs in the same call, so there is no interval in
//! which a collection holds records the tree is not showing.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Children, World};
use acacia_ui_api::{UICollectionId, UIPropertyId};
use acacia_ui_core::node_document::{UIBindingTarget, UIItemSource, UIListLayout};
use acacia_ui_layout::{DirtyFlags, LayoutTree, VisualOrder};
use acacia_ui_style::{
    ComputedStyle, ContainIntrinsicBlockSize, LengthPercentageAuto, MediaEnvironment, StyleContext, StyleResolver,
};

use super::collection::{ProjectedItem, UICollectionRecord, UIProjection};
use super::compiled::{UIItemBinding, UIItemTemplate, UITextSlot};
use super::interaction::DragState;
use super::template_dom::{TemplateRootContainers, TemplateRootDom};
use super::{MountedUIInstance, UISelectionKey};
use crate::components::{UIComputedStyle, UIElement, UILayoutState, UITextState, attach_ui_runtime_components};
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order, ui_children, ui_parent};
use crate::popup::UIPopupAnchor;
use crate::presentation::UIBindingValue;
use crate::presentation::binding::drive;
use crate::systems::UIFocusModality;
use crate::systems::focus::{FocusHandoff, hand_focus};
use crate::systems::inline_layout::build_inline_layout_state;

/// Geometry already measured by the source world of a presentation snapshot.
pub struct ProjectionGeometry {
    pub viewport: [f32; 2],
    pub gap: f32,
    pub origin: f32,
}

impl MountedUIInstance {
    /// The writable text slot of `element`, whether it is a node the document
    /// holds or one a projection made.
    pub(crate) fn text_slot_of(&self, element: Entity) -> Option<UITextSlot> {
        if let Some(slot) = self.text_slot(element) {
            return Some(slot);
        }
        let (view, item) = self.projected_item(element)?;
        let template = self.item_template(self.collection_views[view].template)?;
        let projected = &self.collections.projection(view)?.mounted[item].1;
        let offset = projected.offset_of(element)?;
        let slot = template.text_slot(offset)?;
        Some(UITextSlot {
            element,
            text: slot.text.and_then(|text| projected.nodes.get(text as usize).copied()),
        })
    }

    /// Which view's copy `node` belongs to, and which copy of it, or `None`
    /// when `node` is a node the document holds.
    pub fn projected_item(&self, node: Entity) -> Option<(usize, usize)> {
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
    pub(crate) fn project_collection(&mut self, world: &mut World, collection: UICollectionId) -> bool {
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
            self.pending_scroll_anchors = Some(crate::systems::scroll::anchor::capture(world, self));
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
            let (attached, driven) = self.project_view(world, index, view.element, template, &records, None);
            moved |= attached;
            wrote |= driven;
        }
        moved || wrote
    }

    /// Project `records` into the view at `index`, reporting whether the tree
    /// changed shape and whether any binding wrote.
    pub(crate) fn project_view(
        &mut self,
        world: &mut World,
        index: usize,
        element: Entity,
        template: &UIItemTemplate,
        records: &[UICollectionRecord],
        geometry: Option<ProjectionGeometry>,
    ) -> (bool, bool) {
        self.remember_collection_focus(world);
        let previous_focus = self
            .focused_node
            .map(|node| crate::UIActionSource::new(world, self, node));
        let layout = self.virtual_list_layout(world, index, element);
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
        let tree = world
            .get::<UIElement>(element)
            .is_some_and(|el| el.tag == "acacia-tree-view");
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
            let (viewport, gap, scroll_y, block_end) = {
                let layout_state = world.get::<UILayoutState>(element);
                let taffy_node = layout_state.as_ref().and_then(|l| l.taffy_node);
                let viewport = taffy_node
                    .map(|id| {
                        let layout = self.layout_tree.layout(id);
                        [layout.width, layout.height]
                    })
                    .unwrap_or([0.0, 0.0]);
                let gap = world
                    .get::<UIComputedStyle>(element)
                    .map_or(0.0, |s| s.computed.row_gap.resolve(viewport[1]).max(0.0));
                let scroll_y = layout_state.as_ref().map_or(0.0, |l| l.scroll_offset[1]);
                let block_end = taffy_node.map_or(0.0, |id| self.layout_tree.trailing_inset(id).1);
                (viewport, gap, scroll_y, block_end)
            };
            let origin = self
                .tables
                .iter()
                .find(|table| table.view == element)
                .and_then(|table| {
                    let header = ui_parent(world, self.root, table.header)
                        .filter(|&parent| world.get::<UIElement>(parent).is_some_and(|el| el.tag == "thead"))
                        .unwrap_or(table.header);
                    world.get::<UILayoutState>(header).and_then(|l| l.taffy_node)
                })
                .map(|header| self.layout_tree.layout(header).height + gap)
                .unwrap_or(0.0);
            let geometry = geometry.unwrap_or(ProjectionGeometry { viewport, gap, origin });
            projection.rows.block_end = block_end;
            let offset = projection.rows.sync(&records, source, layout, scroll_y, geometry);
            let extent = Some(projection.rows.total());
            let mut extent_changed = false;
            if let Some(layout_state) = world.get_component_mut::<UILayoutState>(element) {
                if layout_state.scroll_offset[1] != offset {
                    self.placements.invalidate(element);
                    layout_state.scroll_offset[1] = offset;
                }
                if layout_state.virtual_extent != extent {
                    layout_state.virtual_extent = extent;
                    extent_changed = true;
                }
            }
            if extent_changed {
                crate::systems::scroll::invalidate_extents(world, self);
            }
            projection.rows.indices.clone()
        } else {
            (0..records.len()).collect()
        };
        let visible: Vec<_> = indices.iter().map(|&index| records[index].clone()).collect();
        let geometry_changed = previous_offsets != projection.rows.offsets;
        if geometry_changed && let Some(layout_state) = world.get_component_mut::<UILayoutState>(element) {
            layout_state.mark(DirtyFlags::LAYOUT_DIRTY);
        }
        let records = visible.as_slice();
        let reassigned = projection
            .mounted
            .iter()
            .map(|(key, _)| key)
            .ne(records.iter().map(|record| &record.key));
        // Put the projection back while closing popups and ending interactions
        // for outgoing rows so their old element identities still resolve.
        let outgoing_roots: Vec<Entity> = projection
            .mounted
            .iter()
            .filter(|(key, _)| !records.iter().any(|record| &record.key == key))
            .map(|(_, item)| item.root)
            .collect();
        if let Some(slot) = self.collections.projection_mut(index) {
            *slot = projection;
        }
        for root in outgoing_roots {
            self.end_item_interactions(world, root);
        }
        let mut projection = std::mem::take(
            self.collections
                .projection_mut(index)
                .expect("checked collection projection"),
        );
        self.assign(world, &mut projection, template, records);
        for ((_, item), &index) in projection.mounted.iter().zip(&indices) {
            if let Some(el) = world.get_component_mut::<UIElement>(item.root) {
                el.item_depth = tree.then_some(logical[index].1);
                el.item_expanded = el
                    .item_key
                    .as_ref()
                    .filter(|key| tree && branches.contains(key))
                    .map(|key| projection.expanded.contains(key));
            }
        }
        let moved = self.attach(world, element, &projection) || reassigned;
        if let Some(slot) = self.collections.projection_mut(index) {
            *slot = projection;
        }
        self.refresh_collection_selection(world, element);
        self.restore_collection_focus(world, index);
        self.record_collection_focus(world, previous_focus);
        let wrote = self.write_items(world, index, template, records, &indices);
        if moved {
            self.mark_dirty_slot(world, element, DirtyFlags::LAYOUT_DIRTY);
            self.queue_layout_subtree(element);
        }
        (moved, wrote || geometry_changed)
    }

    /// Close popups and end in-flight interactions owned by the item rooted at
    /// `root` and any tooltip hints belonging to its nodes while their
    /// identities still resolve.
    fn end_item_interactions(&mut self, world: &mut World, root: Entity) {
        let mut entities = collect_pre_order(world, root);
        let hints: Vec<Entity> = entities
            .iter()
            .filter_map(|&entity| world.get::<UIElement>(entity).and_then(|el| el.tooltip_node))
            .collect();
        entities.extend(hints);
        let holds = |entity: Entity| entities.contains(&entity);

        let popups: Vec<Entity> = self
            .popups
            .iter()
            .filter(|popup| {
                holds(popup.node)
                    || popup.owner.is_some_and(holds)
                    || matches!(popup.anchor, UIPopupAnchor::Element(node) if holds(node))
            })
            .map(|popup| popup.node)
            .collect();
        for popup in popups {
            self.close_popup_tree(world, popup);
        }

        let restore = self
            .focus_scopes
            .iter()
            .find(|frame| holds(frame.scope))
            .and_then(|frame| frame.restore)
            .filter(|&node| !holds(node));
        if self.focused_node.is_some_and(holds) {
            let logical = self.logical_focus.clone();
            let modality = self.focus_modality;
            hand_focus(
                world,
                self,
                restore,
                UIFocusModality::Programmatic,
                FocusHandoff::HANDED_BACK,
            );
            if restore.is_none() {
                self.logical_focus = logical;
                self.focus_modality = modality;
            }
        }
        self.focus_scopes.retain(|frame| !holds(frame.scope));
        for frame in &mut self.focus_scopes {
            if frame.restore.is_some_and(holds) {
                frame.restore = None;
            }
        }
        if self.hovered_node.is_some_and(holds) {
            self.hovered_node = None;
        }
        if self.pending_paste.as_ref().is_some_and(|paste| holds(paste.control)) {
            self.pending_paste = None;
        }
        if self.scrollbar_grab.as_ref().is_some_and(|grab| holds(grab.node)) {
            self.scrollbar_grab = None;
        }
        if self.scrollbar_hover.is_some_and(|(node, _)| holds(node)) {
            crate::systems::scroll::bar::hover(world, self, None);
        }
        if self
            .tooltip_hover
            .is_some_and(|hover| holds(hover.tooltip) || holds(hover.invoker))
        {
            self.tooltip_hover = None;
        }
        if match self.drag {
            DragState::Resting => false,
            DragState::Pressed { source, .. } => holds(source),
            DragState::Dragging { source, target, .. } => holds(source) || target.is_some_and(holds),
        } {
            self.drag = DragState::Resting;
        }
        if self.typed_field.as_ref().is_some_and(|typed| holds(typed.control)) {
            self.typed_field = None;
        }
        if self
            .focused_field_commit
            .as_ref()
            .is_some_and(|commit| holds(commit.control))
        {
            self.focused_field_commit = None;
        }
        if self
            .pending_field_commit
            .as_ref()
            .is_some_and(|commit| holds(commit.control))
        {
            self.pending_field_commit = None;
        }
        if self
            .slider_drag_commit
            .as_ref()
            .is_some_and(|commit| holds(commit.control))
        {
            self.slider_drag_commit = None;
        }
        self.pending_selections.retain(|pending| !holds(pending.element));
        self.pending_text_selections.retain(|pending| !holds(pending.control));
        self.pending_details_toggles.retain(|&(details, _)| !holds(details));
        let split_grabs = std::mem::take(&mut self.split_grabs);
        self.split_grabs = split_grabs
            .into_iter()
            .filter(|grab| self.resolve(world, grab.element).is_ok_and(|node| !holds(node)))
            .collect();
        self.forgotten_gesture_nodes.extend(entities);
    }

    /// Reconcile mounted items against `records`: keep surviving keys in place,
    /// despawn outgoing ECS subtrees, and spawn fresh ECS subtrees for incoming
    /// records.
    fn assign(
        &mut self,
        world: &mut World,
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
        for item in outgoing {
            self.despawn_item(world, item);
        }
        let mut mounted = Vec::with_capacity(records.len());
        for (record, existing) in records.iter().zip(survivors) {
            let item = match existing {
                Some(item) => item,
                None => {
                    let item = self.materialize(world, template);
                    for &node in &item.nodes {
                        let is_select = {
                            let views = UIWorldViews::new(world);
                            crate::systems::controls::select::is_select(views.tree(self), node)
                        };
                        if is_select {
                            crate::systems::controls::select::initialize_one(world, self, node);
                        }
                        crate::systems::controls::picker::initialize_one(world, self, node);
                        self.sync_default_summary(world, node);
                    }
                    item
                }
            };
            if let Some(el) = world.get_component_mut::<UIElement>(item.root) {
                el.item_key = Some(record.key.clone());
            }
            mounted.push((record.key.clone(), item));
        }
        projection.mounted = mounted;
    }

    /// Tear down one outgoing projected item, removing its layout/cache entries
    /// and despawning its ECS subtree and owned tooltips.
    fn despawn_item(&mut self, world: &mut World, item: ProjectedItem) {
        self.despawn_subtree(world, item.root, &item.nodes);
    }

    /// Tear down `root` and any `extra_nodes`, removing layout, cache, focus,
    /// hover, popup, and structural tracking before despawning the ECS subtree.
    pub(crate) fn despawn_subtree(&mut self, world: &mut World, root: Entity, extra_nodes: &[Entity]) {
        let mut all_entities = collect_pre_order(world, root);
        for &node in extra_nodes {
            if !all_entities.contains(&node) {
                all_entities.push(node);
            }
        }
        let hints: Vec<Entity> = all_entities
            .iter()
            .filter_map(|&entity| world.get::<UIElement>(entity).and_then(|el| el.tooltip_node))
            .collect();
        all_entities.extend(&hints);

        let parent = ui_parent(world, self.root, root);
        if let Some(parent) = parent {
            self.structural_readers.parent_changed(root);
            self.structural_readers.children_changed(parent);
            self.text_changed(world, parent);
        }

        let doc_root = self.root;
        let mut detached_hints = false;
        for &hint in &hints {
            if ui_parent(world, doc_root, hint).is_some() {
                self.structural_readers.parent_changed(hint);
                detached_hints = true;
            }
        }

        if self.focused_node.is_some_and(|focused| all_entities.contains(&focused)) {
            self.focused_node = None;
            self.typed_field = None;
            self.focused_field_commit = None;
        }
        if self.hovered_node.is_some_and(|hovered| all_entities.contains(&hovered)) {
            self.hovered_node = None;
        }
        self.hovered_chain.retain(|entity| !all_entities.contains(entity));
        self.authored_nodes.retain(|entity| !all_entities.contains(entity));
        self.detached_elements.retain(|entity| !all_entities.contains(entity));
        for &entity in &all_entities {
            if self.popups.is_open(entity) {
                self.close_popup(world, entity);
            }
        }

        for &entity in &all_entities {
            let taffy_node = world.get::<UILayoutState>(entity).and_then(|l| l.taffy_node);
            if let Some(taffy_id) = taffy_node {
                self.layout_tree.set_children(taffy_id, &[]);
                self.generated
                    .remove_owner(&mut self.layout_tree, entity, Some(taffy_id));
            } else {
                self.generated.remove_owner(&mut self.layout_tree, entity, None);
            }
        }

        self.drop_inline_nodes(world, |entity| all_entities.contains(&entity));
        self.measure_cache.retain(|key, _| !all_entities.contains(&key.entity));

        for &entity in &all_entities {
            if let Some(taffy_id) = world.get::<UILayoutState>(entity).and_then(|l| l.taffy_node) {
                self.layout_tree.remove_node(taffy_id);
            }
            self.structural_readers.input_changed(entity);
            self.structural_readers.changed_interaction(entity);
            self.structural_readers.selection_changed(entity);
            self.structural_readers.children_changed(entity);
            self.structural_readers.replace(entity, Vec::new());
            self.pending_layout_structure.remove(&entity);
            self.placements.evict(entity);
            self.geometry_cache.remove(entity);
            self.wheel_boxes.remove(&entity);
            self.forgotten_gesture_nodes.push(entity);
            self.pending_scroll_motions
                .push(crate::systems::scroll::wheel::PendingScrollMotion::Stop { node: entity });
        }

        for hint in hints {
            if world.is_alive(hint) {
                world.despawn_recursive(hint);
            }
        }
        if world.is_alive(root) {
            world.despawn_recursive(root);
        }
        for &entity in extra_nodes {
            if world.is_alive(entity) {
                world.despawn(entity);
            }
        }
        if let Some(parent) = parent {
            if world
                .get::<UILayoutState>(parent)
                .is_some_and(|l| l.taffy_node.is_some())
            {
                self.queue_layout_subtree(parent);
            }
            self.mark_dirty_slot(world, parent, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
        }
        if detached_hints
            && world
                .get::<UILayoutState>(doc_root)
                .is_some_and(|l| l.taffy_node.is_some())
        {
            self.queue_layout_subtree(doc_root);
        }
    }

    /// Clone one fresh ECS entity subtree from `template`'s detached prototype
    /// via [`World::clone_entity_recursive`] and attach fresh default runtime
    /// components.
    ///
    /// Its root starts detached until [`Self::attach`] parents it under the
    /// collection view element.
    fn materialize(&mut self, world: &mut World, template: &UIItemTemplate) -> ProjectedItem {
        let root = world
            .clone_entity_recursive(template.root, None)
            .expect("template prototype subtree is alive");
        let nodes = collect_pre_order(world, root);
        attach_ui_runtime_components(world, &nodes);
        ProjectedItem {
            root,
            nodes,
            bound: vec![None; template.bindings.len()],
        }
    }

    /// Make the view's children be what it was authored with followed by the
    /// projected items in record order, reporting whether that changed.
    fn attach(&mut self, world: &mut World, element: Entity, projection: &UIProjection) -> bool {
        let mut desired = self.authored_children.get(&element).cloned().unwrap_or_default();
        for (_, item) in &projection.mounted {
            desired.push(item.root);
        }
        let existing = ui_children(world, element);
        desired.extend(existing.iter().copied().filter(|&child| {
            world
                .get::<UIElement>(child)
                .is_some_and(|el| el.tooltip_owner.is_some() || el.in_picker)
        }));
        if existing == desired {
            return false;
        }
        for &child in &desired {
            if ui_parent(world, self.root, child) != Some(element) {
                self.structural_readers.parent_changed(child);
                world.set_parent(child, element);
            }
        }
        if !desired.is_empty()
            && let Some(children) = world.get_component_mut::<Children>(element)
        {
            children.0 = desired.iter().copied().collect();
        }
        self.text_changed(world, element);
        for child in desired {
            let subtree = collect_pre_order(world, child);
            for node in subtree {
                self.refresh_svg_shape_path(world, node);
                self.sync_tooltip_node(world, node);
                self.sync_default_summary(world, node);
            }
        }
        true
    }

    /// Drive every binding of every projected copy, reporting whether any of
    /// them changed what its element shows.
    fn write_items(
        &mut self,
        world: &mut World,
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
            let item_nodes = item.nodes.clone();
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
                let Some(&target_entity) = item_nodes.get(binding.element as usize) else {
                    continue;
                };
                wrote |= drive(world, self, target_entity, binding.target, &driven, previous.as_ref());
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
    /// collection edits retain their layout nodes and reconcile affected child
    /// lists.
    pub fn rebuild_layout_scaffold(&mut self, world: &mut World) {
        self.scaffold_epoch = self
            .scaffold_epoch
            .checked_add(1)
            .expect("UI layout scaffold epoch exhausted");
        self.pending_layout_structure.clear();
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::Scaffold);
        crate::systems::scroll::invalidate_extents(world, self);
        for index in 0..self.collection_views.len() {
            if let Some(projection) = self.collections.projection_mut(index) {
                projection.rows.spacer = None;
            }
        }
        self.generated.clear();
        self.layout_tree = LayoutTree::new();
        self.placements = Default::default();
        self.structural_readers = Default::default();
        let live_nodes = collect_pre_order(world, self.root);
        let mut taffy_ids = Vec::with_capacity(live_nodes.len());
        {
            let views = UIWorldViews::new(world);
            let tree = views.tree_parts(
                self.root,
                &self.visual_order,
                &self.popups,
                &self.font_metrics,
                self.device_ratio,
            );
            for &entity in &live_nodes {
                let is_replaced = crate::systems::layout::replaced::is_replaced_node(tree, entity);
                let computed = tree.style(entity);
                let fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(computed);
                let top_layer = self.popups.is_open(entity);
                let mut style = acacia_ui_layout::computed_to_taffy_for_element(computed, is_replaced);
                crate::systems::layout::replaced::center_button_content(tree.tag(entity), &mut style);
                #[cfg(any(test, feature = "test-support"))]
                crate::test_support::record(crate::test_support::Work::LayoutNode(entity));
                let node = self.layout_tree.add_node(style, entity);
                self.layout_tree.set_establishes_fixed_containing_block(node, fixed_cb);
                self.layout_tree.set_top_layer(node, top_layer);
                taffy_ids.push((entity, node));
            }
        }
        for (entity, node) in taffy_ids {
            if let Some(layout) = world.get_component_mut::<UILayoutState>(entity) {
                layout.taffy_node = Some(node);
                layout.dirty = DirtyFlags::all();
            }
            if let Some(text_state) = world.get_component_mut::<UITextState>(entity) {
                text_state.shaped = None;
                text_state.measure_key = None;
                text_state.atlas_key = None;
            }
        }
        if let Some(node) = world.get::<UILayoutState>(self.root).and_then(|l| l.taffy_node) {
            self.layout_tree.set_root(node);
        }
        self.visual_order = VisualOrder::default();
        let views = UIWorldViews::new(world);
        let tree = views.tree_parts(
            self.root,
            &self.visual_order,
            &self.popups,
            &self.font_metrics,
            self.device_ratio,
        );
        self.inline_layout = build_inline_layout_state(tree, &mut self.layout_tree);
        self.measure_cache.clear();
        self.geometry_cache.clear();
    }

    /// Resolve a virtual collection's row height or intrinsic block-size estimate
    /// from the item template root's CSS computed style.
    pub fn virtual_list_layout(&self, world: &World, index: usize, element: Entity) -> Option<UIListLayout> {
        let view = self.collection_views.get(index)?;
        let overscan = view.overscan?;
        let template = self.item_templates.get(view.template as usize)?;
        let root_node = world.get::<UIElement>(template.root)?;
        let root_child_count = world.get::<Children>(template.root).map_or(0, |c| c.0.len());
        let media = self.last_style_environment.unwrap_or_default();
        let views = UIWorldViews::new(world);
        let tree = views.tree(self);
        let parent_style = tree.try_style(element)?;
        let probe_entity = Entity::PLACEHOLDER;
        let containers = TemplateRootContainers {
            inner: crate::containers::Containers::stored(tree),
            probe: probe_entity,
            parent: element,
        };
        let inline_style = root_node.inline_declarations();
        let style_attr = (!inline_style.is_empty()).then(|| crate::ecs_dom::format_inline_style(inline_style));
        let probe = TemplateRootDom {
            tree,
            probe: probe_entity,
            parent: element,
            root: &root_node,
            root_child_count,
            inline_style,
            style_attr,
        };
        let (computed, _) = StyleResolver::resolve_with_diagnostics(
            &probe,
            probe_entity,
            Some(parent_style),
            &self.stylesheets,
            StyleContext {
                media,
                containers: &containers,
                fonts: &self.font_metrics,
            },
        );
        let bound_size_varies = self.row_root_size_reads_bound_property(
            tree,
            template,
            &root_node,
            root_child_count,
            parent_style,
            element,
            media,
            &computed,
        );
        if !bound_size_varies
            && let LengthPercentageAuto::Px(height) = computed.height
            && height.is_finite()
            && height > 0.0
        {
            return Some(UIListLayout::Fixed { height, overscan });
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
        Some(UIListLayout::Variable { estimate, overscan })
    }

    #[allow(clippy::too_many_arguments)]
    fn row_root_size_reads_bound_property(
        &self,
        tree: UITreeView<'_, '_>,
        template: &UIItemTemplate,
        root_node: &UIElement,
        root_child_count: usize,
        parent_style: &ComputedStyle,
        element: Entity,
        media: MediaEnvironment,
        base: &ComputedStyle,
    ) -> bool {
        let bound_declarations: Vec<usize> = template
            .bindings
            .iter()
            .filter(|binding| binding.element == 0)
            .filter_map(|binding| match binding.target {
                UIBindingTarget::CustomProperty { declaration } => Some(declaration as usize),
                UIBindingTarget::Property(_) => None,
            })
            .collect();
        if bound_declarations.is_empty() {
            return false;
        }
        let inline_style = root_node.inline_declarations();
        let reads_bound_custom = bound_declarations.iter().any(|&idx| {
            inline_style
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
        let probe_entity = Entity::PLACEHOLDER;
        let containers = TemplateRootContainers {
            inner: crate::containers::Containers::stored(tree),
            probe: probe_entity,
            parent: element,
        };
        let mut probed_inline = inline_style.to_vec();
        for sample in [0.0, 1.0, 1000.0] {
            let mut changed = false;
            for &decl_idx in &bound_declarations {
                if let Some(decl) = probed_inline.get_mut(decl_idx) {
                    changed |= decl.set_custom_property_number(sample);
                }
            }
            if !changed {
                continue;
            }
            let style_attr = Some(crate::ecs_dom::format_inline_style(&probed_inline));
            let probe = TemplateRootDom {
                tree,
                probe: probe_entity,
                parent: element,
                root: root_node,
                root_child_count,
                inline_style: &probed_inline,
                style_attr,
            };
            let (alt, _) = StyleResolver::resolve_with_diagnostics(
                &probe,
                probe_entity,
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

/// What one binding of one projected copy carries for `record`.
fn item_value(binding: &UIItemBinding, record: &UICollectionRecord, position: usize) -> Option<UIBindingValue> {
    match binding.source {
        UIItemSource::Field(field) => record.field(field).cloned(),
        UIItemSource::Key => Some(match binding.target {
            UIBindingTarget::Property(UIPropertyId::SELECTED_KEY) => UIBindingValue::CollectionKey(record.key.clone()),
            _ => UIBindingValue::text(key_text(&record.key)),
        }),
        UIItemSource::Index => Some(match binding.target {
            UIBindingTarget::Property(UIPropertyId::SELECTED_INDEX) => UIBindingValue::integer(position as i64),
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
