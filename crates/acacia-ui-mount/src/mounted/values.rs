//! Runtime mutations on mounted UI element and text ECS components: control
//! values, text, classes, custom states and style overrides.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UIStateId;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UIDynamicSourceId;
use acacia_ui_style::PseudoState;

use super::{MountedUIInstance, UIHandleRefusal};
use crate::components::{UIComputedStyle, UIControlState, UIElement, UILayoutState, UIText, VectorImageSource};
use crate::ecs_dom::{UIWorldViews, ui_children, ui_parent};

/// One record's stable identity, as the instance that selected it holds it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum UISelectionKey {
    /// A stable integer key.
    Integer(i64),
    /// A stable text key.
    Text(String),
}

impl UISelectionKey {
    /// Canonical `acacia-value` shape carried by this selection key.
    pub const fn value_shape(&self) -> acacia_value::ValueShape {
        match self {
            Self::Integer(_) => acacia_value::ValueShape::Int,
            Self::Text(_) => acacia_value::ValueShape::String,
        }
    }
}

/// What one element has selected.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MountedSelection {
    /// The selected position, when the selection was written as one.
    pub index: Option<i64>,
    /// The selected keys, when the selection was written as keys.
    pub keys: Vec<UISelectionKey>,
}

impl MountedUIInstance {
    /// One value of a mounted element, by entity.
    pub fn value_at(&self, world: &World, entity: Entity, name: &str) -> Option<String> {
        let views = UIWorldViews::new(world);
        views.tree(self).value(entity, name).map(str::to_owned)
    }

    /// Whether the control at `entity` is checked.
    pub fn is_checked(&self, world: &World, entity: Entity) -> bool {
        let views = UIWorldViews::new(world);
        views.tree(self).is_checked(entity)
    }

    /// Whether the control at `entity` is disabled.
    pub fn is_disabled(&self, world: &World, entity: Entity) -> bool {
        let views = UIWorldViews::new(world);
        views.tree(self).is_disabled(entity)
    }

    /// The text one text node or button displays.
    pub fn text_at(&self, world: &World, entity: Entity) -> Option<String> {
        let views = UIWorldViews::new(world);
        views.tree(self).text(entity).map(str::to_owned)
    }

    /// The element's own text, across its direct text runs.
    pub fn direct_text_content(&self, world: &World, entity: Entity) -> Option<String> {
        let views = UIWorldViews::new(world);
        views.tree(self).direct_text_content(entity)
    }

    /// The classes the element at `entity` matches with.
    pub fn classes_at(&self, world: &World, entity: Entity) -> Vec<String> {
        world
            .get::<UIElement>(entity)
            .map(|el| el.classes().to_vec())
            .unwrap_or_default()
    }

    /// The custom presentation states set on `entity`.
    pub fn custom_states_at(&self, world: &World, entity: Entity) -> Vec<UIStateId> {
        world
            .get::<UIElement>(entity)
            .map(|el| el.custom_states.clone())
            .unwrap_or_default()
    }

    /// Whether `entity` has one custom presentation state.
    pub fn custom_state_at(&self, world: &World, entity: Entity, state: UIStateId) -> bool {
        world
            .get::<UIElement>(entity)
            .is_some_and(|el| el.has_custom_state(state))
    }

    /// Effective custom material referenced by `entity`.
    pub fn material_source_at(&self, world: &World, entity: Entity) -> acacia_ui_style::MaterialSource {
        world
            .get::<UIComputedStyle>(entity)
            .map(|s| s.computed().material.clone())
            .unwrap_or_default()
    }

    /// Read an element's effective material property value: resolved
    /// style/override first, falling back to the loaded material asset default.
    pub fn material_property_in_world(
        &self,
        entity: Entity,
        world: &World,
        property: &str,
    ) -> Option<acacia_value::Value> {
        if let Some(style) = world.get::<UIComputedStyle>(entity)
            && let Some(value) = style.computed().material_properties.get(property)
        {
            return Some(value.clone());
        }
        world
            .get_resource::<acacia_loader::AssetServer>()
            .and_then(|assets| self.material_property_default_at(world, entity, &assets, property))
    }

    /// Resolve the effective material asset property default for `entity`.
    pub fn material_property_default_at(
        &self,
        world: &World,
        entity: Entity,
        assets: &acacia_loader::AssetServer,
        property: &str,
    ) -> Option<acacia_value::Value> {
        let loaded = match self.material_source_at(world, entity) {
            acacia_ui_style::MaterialSource::None => return None,
            acacia_ui_style::MaterialSource::Url(url) => acacia_ui_paint::material::load_by_key(assets, &url)?,
            acacia_ui_style::MaterialSource::Asset(id) => acacia_ui_paint::material::load_by_id(assets, id)?,
        };
        acacia_ui_paint::material::property_value(&loaded, property).map(|(_, value)| value)
    }

    /// Replace `entity`'s interaction flags and notify relational selector
    /// readers.
    pub fn set_pseudo_state(&mut self, world: &mut World, entity: Entity, state: PseudoState) {
        let Some(mut control) = world.get_component_mut::<UIControlState>(entity) else {
            return;
        };
        if control.pseudo_state != state {
            control.pseudo_state = state;
            self.structural_readers.changed_interaction(entity);
        }
    }

    /// Replace this `<img>`'s resolved vector drawing, dirtying paint and
    /// evicting cached geometry.
    pub fn set_vector_image(&mut self, world: &mut World, entity: Entity, image: Option<VectorImageSource>) {
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
            layout.vector_image = image.map(Box::new);
            layout.mark(DirtyFlags::PAINT_DIRTY);
        }
        self.geometry_cache.remove(entity);
    }

    /// Set or clear one custom presentation state on `entity`, reporting
    /// whether it changed.
    pub fn write_custom_state_slot(
        &mut self,
        world: &mut World,
        entity: Entity,
        state: UIStateId,
        enabled: bool,
    ) -> bool {
        let Some(mut element) = world.get_component_mut::<UIElement>(entity) else {
            return false;
        };
        let states = &mut element.custom_states;
        let changed = match (states.binary_search(&state), enabled) {
            (Err(slot), true) => {
                states.insert(slot, state);
                true
            }
            (Ok(slot), false) => {
                states.remove(slot);
                true
            }
            _ => false,
        };
        if changed {
            self.structural_readers.input_changed(entity);
            self.mark_dirty_slot(world, entity, DirtyFlags::STYLE_DIRTY);
        }
        changed
    }

    /// The dynamic image source attached to `entity`.
    pub fn dynamic_image_at(&self, world: &World, entity: Entity) -> Option<UIDynamicSourceId> {
        let views = UIWorldViews::new(world);
        views.tree(self).dynamic_image(entity)
    }

    /// Attach or clear the dynamic image source `entity` draws, reporting
    /// whether it changed.
    pub fn set_dynamic_image_slot(
        &mut self,
        world: &mut World,
        entity: Entity,
        source: Option<UIDynamicSourceId>,
    ) -> bool {
        self.set_image_source_slot(world, entity, source.map(acacia_ui_paint::UIImageSource::Dynamic))
    }

    /// Write or clear an element's runtime display text override directly.
    pub fn set_runtime_text_slot(&mut self, world: &mut World, entity: Entity, text: Option<&str>) -> bool {
        let next = text.map(str::to_owned);
        let Some(mut element) = world.get_component_mut::<UIElement>(entity) else {
            return false;
        };
        if element.text == next {
            return false;
        }
        let was_empty = element.text.as_deref().is_none_or(str::is_empty);
        let is_empty = next.as_deref().is_none_or(str::is_empty);
        element.text = next;
        self.text_changed(world, entity);
        if was_empty != is_empty {
            self.structural_readers.children_changed(entity);
            self.mark_dirty_slot(world, entity, DirtyFlags::STYLE_DIRTY);
        }
        self.mark_dirty_slot(world, entity, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
            layout.mark_exactly(DirtyFlags::SEMANTICS_DIRTY);
        }
        true
    }

    pub fn set_image_source_slot(
        &mut self,
        world: &mut World,
        entity: Entity,
        source: Option<acacia_ui_paint::UIImageSource>,
    ) -> bool {
        if world.get::<UILayoutState>(entity).map(|l| l.image_source.clone()) == Some(source.clone()) {
            return false;
        }
        let was_replaced = {
            let views = UIWorldViews::new(world);
            crate::systems::layout::replaced::is_replaced_node(views.tree(self), entity)
        };
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
            layout.image_source = source;
        }
        let is_replaced = {
            let views = UIWorldViews::new(world);
            crate::systems::layout::replaced::is_replaced_node(views.tree(self), entity)
        };
        if was_replaced != is_replaced {
            // An inline box that shows an image stacks as one atomic box.
            self.marks.restacked();
            crate::systems::layout::replaced::sync_node_taffy_style(&UIWorldViews::new(world), self, entity);
        }
        self.mark_dirty_slot(world, entity, DirtyFlags::PAINT_DIRTY);
        true
    }

    /// Whether `entity` carries the HTML `hidden` attribute.
    pub fn is_hidden_at(&self, world: &World, entity: Entity) -> bool {
        let views = UIWorldViews::new(world);
        views.tree(self).is_hidden(entity)
    }

    /// Set or remove the HTML `hidden` attribute on `entity`, reporting
    /// whether it changed.
    pub fn set_hidden_slot(&mut self, world: &mut World, entity: Entity, hidden: bool) -> bool {
        let own_hidden = world
            .get::<UIElement>(entity)
            .is_some_and(|el| matches!(el.own_attribute("hidden"), Some(value) if value != "false"));
        if own_hidden == hidden {
            return false;
        }
        if hidden {
            self.set_value_slot(world, entity, "hidden", "")
        } else {
            self.clear_value_slot(world, entity, "hidden")
        }
    }

    /// Write one attribute value onto a mounted element, reporting whether it
    /// changed.
    pub fn set_value_slot(&mut self, world: &mut World, entity: Entity, name: &str, value: &str) -> bool {
        let (sanitized, same, select_owner, had_enabled, was_details_open, tag) = {
            let views = UIWorldViews::new(world);
            let tree = views.tree(self);
            let sanitized = crate::systems::controls::picker::sanitize_write(tree, entity, name, value);
            let effective = sanitized.as_deref().unwrap_or(value);
            let same = tree.own_attribute(entity, name) == Some(effective);
            let select_owner = crate::systems::controls::select::option_owner(tree, entity)
                .or_else(|| crate::systems::controls::select::optgroup_owner(tree, entity));
            let had_enabled = select_owner
                .map(|select| crate::systems::controls::select::has_enabled_option(tree, select))
                .unwrap_or(false);
            let tag = tree.tag(entity).to_owned();
            let was_details_open =
                tag == "details" && name == "open" && crate::systems::controls::panels::expanded(tree, entity);
            (sanitized, same, select_owner, had_enabled, was_details_open, tag)
        };
        if same {
            return false;
        }
        let value = sanitized.as_deref().unwrap_or(value);
        if let Some(mut element) = world.get_component_mut::<UIElement>(entity) {
            element.removed.retain(|removed| removed != name);
            match element.values.iter_mut().find(|(slot, _)| slot == name) {
                Some(slot) => slot.1 = value.to_owned(),
                None => element.values.push((name.to_owned(), value.to_owned())),
            }
        }
        self.invalidate_attribute(world, entity, name);
        crate::systems::controls::panels::value_changed(world, self, entity, name, was_details_open);
        crate::systems::controls::split::value_changed(world, self, entity, name);
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
            layout.mark_exactly(DirtyFlags::SEMANTICS_DIRTY);
        }
        if (tag == "progress" && matches!(name, "value" | "max"))
            || (tag == "path" && matches!(name, "d" | "stroke-width"))
            || (tag == "img" && name == "src")
            || (tag == "video" && matches!(name, "src" | "poster"))
        {
            self.mark_dirty_slot(world, entity, DirtyFlags::PAINT_DIRTY);
        }
        self.apply_svg_attribute_invalidation(world, entity, name);
        if name == crate::popup::authored::TITLE {
            self.sync_tooltip_node(world, entity);
        }
        if name == "value"
            && let Some(parent) = ui_parent(world, self.root, entity)
        {
            let has_selection = world
                .get::<UIControlState>(parent)
                .is_some_and(|c| c.selection.index.is_some() || !c.selection.keys.is_empty());
            if has_selection {
                self.sync_selection_aria(world, parent);
            }
        }
        self.relabel_input_button(world, entity, name);
        crate::systems::controls::picker::attribute_written(world, self, entity, name, false);
        if let Some(select) = select_owner {
            self.notify_select_option_attribute(world, entity, select, name, had_enabled);
        }
        true
    }

    fn relabel_input_button(&mut self, world: &mut World, entity: Entity, name: &str) {
        if name != "value" {
            return;
        }
        let is_input_button = {
            let views = UIWorldViews::new(world);
            let tree = views.tree(self);
            tree.tag(entity) == "input"
                && crate::systems::controls::control_kind(tree, entity)
                    == Some(crate::systems::controls::ControlKind::Button)
        };
        if !is_input_button {
            return;
        }
        self.mark_dirty_slot(world, entity, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
        if !self.inline_layout.manages(entity) && !self.inline_layout.contexts.contains_key(&entity) {
            self.queue_layout_subtree(entity);
            crate::systems::inline_layout::stage_context(world, self, entity);
        }
    }

    /// Remove one attribute from a mounted element, hiding any authored value.
    pub fn clear_value_slot(&mut self, world: &mut World, entity: Entity, name: &str) -> bool {
        let (select_owner, had_enabled, was_details_open, tag) = {
            let views = UIWorldViews::new(world);
            let tree = views.tree(self);
            let select_owner = crate::systems::controls::select::option_owner(tree, entity)
                .or_else(|| crate::systems::controls::select::optgroup_owner(tree, entity));
            let had_enabled = select_owner
                .map(|select| crate::systems::controls::select::has_enabled_option(tree, select))
                .unwrap_or(false);
            let tag = tree.tag(entity).to_owned();
            let was_details_open =
                tag == "details" && name == "open" && crate::systems::controls::panels::expanded(tree, entity);
            (select_owner, had_enabled, was_details_open, tag)
        };
        let Some(mut element) = world.get_component_mut::<UIElement>(entity) else {
            return false;
        };
        let authored = element.authored_attribute(name).is_some();
        let written = element.values.iter().position(|(slot, _)| slot == name);
        let hides_authored = authored && !element.removed.iter().any(|removed| removed == name);
        if written.is_none() && !hides_authored {
            return false;
        }
        if let Some(pos) = written {
            element.values.remove(pos);
        }
        if authored {
            element.removed.push(name.to_owned());
        }
        self.invalidate_attribute(world, entity, name);
        crate::systems::controls::panels::value_changed(world, self, entity, name, was_details_open);
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
            layout.mark_exactly(DirtyFlags::SEMANTICS_DIRTY);
        }
        if tag == "progress" && matches!(name, "value" | "max") {
            self.mark_dirty_slot(world, entity, DirtyFlags::PAINT_DIRTY);
        }
        self.relabel_input_button(world, entity, name);
        self.apply_svg_attribute_invalidation(world, entity, name);
        if name == crate::popup::authored::TITLE {
            self.sync_tooltip_node(world, entity);
        }
        crate::systems::controls::picker::attribute_written(world, self, entity, name, true);
        if let Some(select) = select_owner {
            self.notify_select_option_attribute(world, entity, select, name, had_enabled);
        }
        true
    }

    fn invalidate_attribute(&mut self, world: &mut World, entity: Entity, name: &str) {
        // What kind of control an element is decides how its box clips, and
        // an attribute says it.
        self.marks.restacked();
        if acacia_ui_style::cascade::attribute_affects_style(&self.stylesheets, name) {
            self.structural_readers.input_changed(entity);
            self.mark_dirty_slot(world, entity, DirtyFlags::STYLE_DIRTY);
        }
        let (is_text_input, tag) = {
            let views = UIWorldViews::new(world);
            let tree = views.tree(self);
            (
                crate::systems::controls::is_text_input(tree, entity),
                tree.tag(entity).to_owned(),
            )
        };
        match name {
            "value" if is_text_input => self.text_changed(world, entity),
            "dir" => {
                if let Some(parent) = ui_parent(world, self.root, entity) {
                    self.text_changed(world, parent);
                }
            }
            _ => {}
        }
        if (matches!(name, "colspan" | "rowspan") && matches!(tag.as_str(), "td" | "th"))
            || (matches!(name, "cols" | "rows") && tag == "textarea")
            || (name == "size" && tag == "input")
        {
            self.mark_dirty_slot(world, entity, DirtyFlags::LAYOUT_DIRTY);
        }
    }

    fn notify_select_option_attribute(
        &mut self,
        world: &mut World,
        entity: Entity,
        select: Entity,
        name: &str,
        had_enabled: bool,
    ) {
        if name == "label" {
            crate::systems::controls::select::sync_display(world, self, select);
        } else if name == "hidden" {
            crate::systems::controls::select::reconcile_active(world, self, select);
        } else if matches!(name, "value" | "disabled") {
            let is_optgroup = world.get::<UIElement>(entity).is_some_and(|el| el.tag == "optgroup");
            if is_optgroup && name == "disabled" {
                for child in ui_children(world, entity) {
                    self.mark_dirty_slot(world, child, DirtyFlags::STYLE_DIRTY);
                }
            }
            crate::systems::controls::select::reconcile_options(world, self, select, had_enabled);
        }
    }

    fn apply_svg_attribute_invalidation(&mut self, world: &mut World, entity: Entity, name: &str) {
        let Some(tag) = world.get::<UIElement>(entity).map(|el| el.tag.clone()) else {
            return;
        };
        let is_shape = matches!(tag.as_str(), "circle" | "line" | "rect");
        let is_svg = tag == "svg";
        let is_svg_element = is_svg || is_shape || tag == "path";
        if is_shape {
            if matches!(
                name,
                "cx" | "cy" | "r" | "x1" | "y1" | "x2" | "y2" | "x" | "y" | "width" | "height" | "rx"
            ) {
                self.refresh_svg_shape_paths(world, &[entity]);
                self.mark_dirty_slot(world, entity, DirtyFlags::PAINT_DIRTY);
            } else if name == "stroke-width" {
                self.mark_dirty_slot(world, entity, DirtyFlags::PAINT_DIRTY);
            }
        } else if is_svg {
            if name == "viewBox" {
                self.mark_dirty_slot(world, entity, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
                self.mark_svg_descendants_paint_dirty(world, entity);
            } else if name == "stroke-width" {
                self.mark_svg_descendants_paint_dirty(world, entity);
            }
        }
        if is_svg_element && matches!(name, "fill" | "stroke" | "stroke-linecap" | "stroke-linejoin") {
            self.mark_dirty_slot(world, entity, DirtyFlags::STYLE_DIRTY);
        }
    }

    /// Notify ancestors whose automatic direction reads text at `node`.
    pub(crate) fn text_changed(&mut self, world: &World, node: Entity) {
        let mut current = if world.get::<UIText>(node).is_some() {
            ui_parent(world, self.root, node)
        } else {
            Some(node)
        };
        let views = UIWorldViews::new(world);
        let tree = views.tree_parts(
            self.root,
            &self.visual_order,
            &self.popups,
            &self.font_metrics,
            self.device_ratio,
        );
        while let Some(element) = current {
            self.structural_readers.text_changed(element);
            if !tree.text_counts_around(element) {
                break;
            }
            current = tree.parent(element);
        }
    }

    /// Replace the text of an element's writable text slot, reporting whether
    /// it changed.
    pub fn write_text_slot(
        &mut self,
        world: &mut World,
        element: Entity,
        value: &str,
    ) -> Result<bool, UIHandleRefusal> {
        let slot = self.text_slot_of(element).ok_or(UIHandleRefusal::NotWritableText)?;
        let current = self.direct_text_content(world, element);
        if current.as_deref() == Some(value) {
            return Ok(false);
        }
        let was_empty = current.unwrap_or_default().is_empty();
        let target = slot.text.unwrap_or(element);
        if slot.text.is_some() {
            if let Some(mut text) = world.get_component_mut::<UIText>(target) {
                text.runtime = Some(value.to_owned());
            }
        } else if let Some(mut el) = world.get_component_mut::<UIElement>(target) {
            el.text = Some(value.to_owned());
        }
        self.text_changed(world, element);
        self.mark_dirty_slot(world, target, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(element) {
            layout.mark(DirtyFlags::PAINT_DIRTY);
        }
        let is_numeric = {
            let views = UIWorldViews::new(world);
            crate::systems::controls::field_variant::is_numeric(views.tree(self), element)
        };
        if was_empty != value.is_empty() || is_numeric {
            self.structural_readers.children_changed(element);
            self.structural_readers.input_changed(element);
            self.mark_dirty_slot(world, element, DirtyFlags::STYLE_DIRTY);
        }
        crate::systems::controls::field_variant::accept_number(world, self, element, value);
        let needs_inline_stage = slot.text.is_none()
            && !self.inline_layout.manages(element)
            && !self.inline_layout.contexts.contains_key(&element)
            && {
                let views = UIWorldViews::new(world);
                let tree = views.tree(self);
                !crate::systems::controls::is_text_input(tree, element)
                    && !crate::systems::controls::select::is_select(tree, element)
            };
        if needs_inline_stage {
            self.queue_layout_subtree(element);
            crate::systems::inline_layout::stage_context(world, self, element);
        }
        let select_owner = {
            let views = UIWorldViews::new(world);
            crate::systems::controls::select::option_owner(views.tree(self), element)
        };
        if let Some(select) = select_owner {
            crate::systems::controls::select::sync_display(world, self, select);
        }
        Ok(true)
    }

    /// Add or remove one class on a mounted element, reporting whether it
    /// changed.
    pub fn write_class_slot(&mut self, world: &mut World, element: Entity, class_name: &str, enabled: bool) -> bool {
        let Some(mut el) = world.get_component_mut::<UIElement>(element) else {
            return false;
        };
        let mut classes = match el.classes.take() {
            Some(classes) => classes,
            None => el.authored_classes.clone(),
        };
        let existing = classes.iter().position(|class| class == class_name);
        let changed = match (existing, enabled) {
            (None, true) => {
                classes.push(class_name.to_owned());
                true
            }
            (Some(slot), false) => {
                classes.remove(slot);
                true
            }
            _ => false,
        };
        el.classes = Some(classes);
        if changed {
            self.structural_readers.input_changed(element);
            self.mark_dirty_slot(world, element, DirtyFlags::STYLE_DIRTY);
        }
        changed
    }

    /// Update one compiled inline custom property declaration on `element` to
    /// a finite number, copying authored declarations on first write.
    pub(crate) fn write_bound_custom_property(
        &mut self,
        world: &mut World,
        element: Entity,
        declaration: u32,
        value: f64,
    ) -> bool {
        if !value.is_finite() {
            return false;
        }
        let decl_idx = declaration as usize;
        let Some(mut el) = world.get_component_mut::<UIElement>(element) else {
            return false;
        };
        let changed = if let Some(inline) = el.inline_style.as_mut() {
            inline
                .get_mut(decl_idx)
                .is_some_and(|decl| decl.set_custom_property_number(value))
        } else {
            let Some(authored) = el.authored_inline_style.get(decl_idx) else {
                return false;
            };
            let mut probe = authored.clone();
            if !probe.set_custom_property_number(value) {
                return false;
            }
            let mut copied = el.authored_inline_style.clone();
            copied[decl_idx] = probe;
            el.inline_style = Some(copied);
            true
        };
        let hint = el.tooltip_node;
        if changed {
            el.style_attribute = std::sync::OnceLock::new();
            self.structural_readers.input_changed(element);
            if let Some(mut layout) = world.get_component_mut::<UILayoutState>(element) {
                layout.mark(DirtyFlags::STYLE_DIRTY);
            }
            if let Some(hint) = hint
                && let Some(mut layout) = world.get_component_mut::<UILayoutState>(hint)
            {
                layout.mark(DirtyFlags::STYLE_DIRTY);
            }
        }
        changed
    }

    /// Write engine-owned inline style declarations after authored ones.
    pub(crate) fn write_engine_style(&mut self, world: &mut World, element: Entity, css: &str) -> bool {
        let Some(mut el) = world.get_component_mut::<UIElement>(element) else {
            return false;
        };
        let authored = el.authored_inline_style.len();
        let mut declarations = el
            .inline_style
            .clone()
            .unwrap_or_else(|| el.authored_inline_style.clone());
        declarations.truncate(authored);
        declarations.extend(acacia_ui_style::parse_inline_style(css));
        if declarations.as_slice() == el.inline_declarations() {
            return false;
        }
        el.inline_style = Some(declarations);
        el.style_attribute = std::sync::OnceLock::new();
        self.structural_readers.input_changed(element);
        self.mark_dirty_slot(world, element, DirtyFlags::STYLE_DIRTY);
        true
    }

    /// One value of the element `handle` names.
    pub fn value(&self, world: &World, handle: Entity, name: &str) -> Result<Option<String>, UIHandleRefusal> {
        let element = self.resolve(world, handle)?;
        Ok(self.value_at(world, element, name))
    }

    /// Write one value onto the element `handle` names.
    pub fn set_value(
        &mut self,
        world: &mut World,
        handle: Entity,
        name: &str,
        value: &str,
    ) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(world, handle)?;
        Ok(self.set_value_slot(world, element, name, value))
    }

    /// The text of the element `handle` names.
    pub fn read_text(&self, world: &World, handle: Entity) -> Result<Option<String>, UIHandleRefusal> {
        let element = self.resolve(world, handle)?;
        Ok(self.direct_text_content(world, element))
    }

    /// Replace the text of the writable text slot `handle` names.
    pub fn write_text(&mut self, world: &mut World, handle: Entity, value: &str) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(world, handle)?;
        self.write_text_slot(world, element, value)
    }

    /// Add or remove one class on the element `handle` names.
    pub fn write_class(
        &mut self,
        world: &mut World,
        handle: Entity,
        class_name: &str,
        enabled: bool,
    ) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(world, handle)?;
        Ok(self.write_class_slot(world, element, class_name, enabled))
    }

    /// Whether the element `handle` names has one custom presentation state.
    pub fn custom_state(&self, world: &World, handle: Entity, state: UIStateId) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(world, handle)?;
        Ok(self.custom_state_at(world, element, state))
    }

    /// Set or clear one custom presentation state on the element `handle` names.
    pub fn write_custom_state(
        &mut self,
        world: &mut World,
        handle: Entity,
        state: UIStateId,
        enabled: bool,
    ) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(world, handle)?;
        Ok(self.write_custom_state_slot(world, element, state, enabled))
    }
}
