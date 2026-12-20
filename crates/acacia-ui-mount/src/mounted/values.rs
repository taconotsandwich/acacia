//! What a mounted instance made of the document: control values, text, classes,
//! custom states and style overrides.
//!
//! Every write here is the instance's. The authored document keeps saying what
//! the author wrote, so a reload or a second mount of the same document starts
//! from the authored baseline again.

use acacia_ui_api::{UIElementId, UIStateId};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UIDynamicSourceId;

use super::{MountedUIInstance, UIHandleRefusal};

mod view;
pub(crate) use view::{format_inline_style, node_audio_cue};

/// One record's stable identity, as the instance that selected it holds it.
///
/// The wire spelling of a key is `UICollectionKey`, whose text points into the
/// message arena it travelled in. This is the same key owned by the mounted
/// instance, so a selection outlives the message that set it.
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
///
/// A selection is one fact with two spellings: the position of a record among
/// the ones the element was given, or the key of the record itself. Only the
/// spelling that was written is kept -- until an element is given records there
/// is nothing to translate a position into a key with -- so writing one clears
/// the other, and reading the other answers with nothing rather than a guess.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MountedSelection {
    /// The selected position, when the selection was written as one.
    pub index: Option<i64>,
    /// The selected keys, when the selection was written as keys. At most one
    /// while the element selects a single record.
    pub keys: Vec<UISelectionKey>,
}

impl MountedUIInstance {
    /// One value of a mounted element, by node index.
    pub fn value_at(&self, idx: u32, name: &str) -> Option<&str> {
        self.view().value(idx, name)
    }

    /// Whether the control at `idx` is checked.
    pub fn is_checked(&self, idx: u32) -> bool {
        self.view().is_checked(idx)
    }

    /// Whether the control at `idx` is disabled.
    pub fn is_disabled(&self, idx: u32) -> bool {
        self.view().is_disabled(idx)
    }

    /// The text one text node displays.
    pub fn text_at(&self, idx: u32) -> Option<&str> {
        self.view().text(idx)
    }

    /// The element's own text, across its direct text runs.
    pub fn direct_text_content(&self, idx: u32) -> Option<String> {
        self.view().direct_text_content(idx)
    }

    /// The classes the element at `idx` matches with.
    pub fn classes_at(&self, idx: u32) -> &[String] {
        self.view().classes(idx)
    }

    /// The custom presentation states set on the element at `idx`.
    pub fn custom_states_at(&self, idx: u32) -> &[UIStateId] {
        self.view().custom_states(idx)
    }

    /// Whether the element at `idx` has one custom presentation state.
    pub fn custom_state_at(&self, idx: u32, state: UIStateId) -> bool {
        self.view().has_custom_state(idx, state)
    }

    /// Effective custom material referenced by the element at `idx`.
    pub fn material_source_at(&self, idx: u32) -> acacia_ui_style::MaterialSource {
        self.view().material_source(idx)
    }

    /// Read an element's effective material property value: resolved style/override first,
    /// falling back to the loaded material asset default in `world`.
    pub fn material_property_in_world(
        &self,
        idx: u32,
        world: &acacia_ecs::World,
        property: &str,
    ) -> Option<acacia_value::Value> {
        if let Some(value) = self.style(idx).material_properties.get(property) {
            return Some(value.clone());
        }
        world
            .get_resource::<acacia_loader::AssetServer>()
            .and_then(|assets| self.material_property_default_at(idx, &assets, property))
    }

    /// Resolve the effective material asset property default for `idx` when loaded.
    pub fn material_property_default_at(
        &self,
        idx: u32,
        assets: &acacia_loader::AssetServer,
        property: &str,
    ) -> Option<acacia_value::Value> {
        let loaded = match self.view().material_source(idx) {
            acacia_ui_style::MaterialSource::None => return None,
            acacia_ui_style::MaterialSource::Url(url) => acacia_ui_paint::material::load_by_key(assets, &url)?,
            acacia_ui_style::MaterialSource::Asset(id) => acacia_ui_paint::material::load_by_id(assets, id)?,
        };
        acacia_ui_paint::material::property_value(&loaded, property).map(|(_, value)| value)
    }

    /// Set or clear one custom presentation state on the element at `idx`,
    /// reporting whether it changed.
    ///
    /// A state is one of the things rules select on, so a change costs what a
    /// class toggle costs: this element restyles, and so does everything that
    /// inherits from it. Nothing else is recomputed, because a state is not a
    /// value, a box or a glyph.
    pub(super) fn write_custom_state_slot(&mut self, idx: u32, state: UIStateId, enabled: bool) -> bool {
        let states = &mut self.nodes[idx as usize].custom_states;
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
            // Restyling computes what the rules this state matches actually
            // cost.
            self.structural_readers.input_changed(idx);
            self.mark_dirty_slot(idx, DirtyFlags::STYLE_DIRTY);
        }
        changed
    }

    /// The dynamic image source attached to the element at `idx`.
    pub fn dynamic_image_at(&self, idx: u32) -> Option<UIDynamicSourceId> {
        self.view().dynamic_image(idx)
    }

    /// Attach or clear the dynamic image source the element at `idx` draws,
    /// reporting whether it changed.
    ///
    /// The node repaints when it changes: what it draws is a different image
    /// from what it drew, and its box is unchanged, so this costs a repaint and
    /// no relayout.
    pub(super) fn set_dynamic_image_slot(&mut self, idx: u32, source: Option<UIDynamicSourceId>) -> bool {
        self.set_image_source_slot(idx, source.map(acacia_ui_paint::UIImageSource::Dynamic))
    }

    /// Write or clear an element's runtime display text override directly.
    pub(super) fn set_runtime_text_slot(&mut self, idx: u32, text: Option<&str>) -> bool {
        let next = text.map(str::to_owned);
        if self.nodes[idx as usize].text == next {
            return false;
        }
        let was_empty = self.nodes[idx as usize].text.as_deref().is_none_or(str::is_empty);
        let is_empty = next.as_deref().is_none_or(str::is_empty);
        self.nodes[idx as usize].text = next;
        self.text_changed(idx);
        if was_empty != is_empty {
            self.structural_readers.children_changed(idx);
            self.mark_dirty_slot(idx, DirtyFlags::STYLE_DIRTY);
        }
        self.mark_dirty_slot(idx, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
        self.nodes[idx as usize].dirty.insert(DirtyFlags::SEMANTICS_DIRTY);
        true
    }

    pub(super) fn set_image_source_slot(&mut self, idx: u32, source: Option<acacia_ui_paint::UIImageSource>) -> bool {
        if self.nodes[idx as usize].image_source == source {
            return false;
        }
        let was_replaced = crate::systems::layout::replaced::is_replaced_node(self.view(), idx);
        self.nodes[idx as usize].image_source = source;
        let is_replaced = crate::systems::layout::replaced::is_replaced_node(self.view(), idx);
        if was_replaced != is_replaced {
            crate::systems::layout::replaced::sync_node_taffy_style(self, idx);
        }
        self.mark_dirty_slot(idx, DirtyFlags::PAINT_DIRTY);
        true
    }

    /// Whether the runtime shows the node at `idx`.
    pub fn is_visible_at(&self, idx: u32) -> bool {
        self.view().is_visible(idx)
    }

    /// Open or close the runtime visibility gate on the node at `idx`,
    /// reporting whether it changed.
    ///
    /// The gate is applied where styles resolve, so what closing it costs is
    /// what `display: none` costs, computed from the longhand's own damage like
    /// any other style change.
    pub(super) fn set_visible_slot(&mut self, idx: u32, visible: bool) -> bool {
        if self.nodes[idx as usize].visible == visible {
            return false;
        }
        self.nodes[idx as usize].visible = visible;
        self.mark_dirty_slot(idx, DirtyFlags::STYLE_DIRTY);
        if let Some(select) = crate::systems::controls::select::option_owner(self.view(), idx)
            .or_else(|| crate::systems::controls::select::optgroup_owner(self.view(), idx))
        {
            crate::systems::controls::select::reconcile_active(self, select);
        }
        true
    }

    /// Write one value onto a mounted element, reporting whether it changed.
    ///
    /// What the write costs to lay out or paint is not decided here: a caller
    /// that knows marks it. What it costs a reader is not the caller's to know
    /// -- a mounted value is control state, and a control that changed says
    /// something else -- so the semantic derivation is staled here, and so is
    /// the style of any element whose value a selector reads.
    pub(super) fn set_value_slot(&mut self, idx: u32, name: &str, value: &str) -> bool {
        let sanitized = crate::systems::controls::picker::sanitize_write(self.view(), idx, name, value);
        let value = sanitized.as_deref().unwrap_or(value);
        if self.view().value(idx, name) == Some(value) {
            return false;
        }
        let select_owner = crate::systems::controls::select::option_owner(self.view(), idx)
            .or_else(|| crate::systems::controls::select::optgroup_owner(self.view(), idx));
        let had_enabled = select_owner
            .map(|select| crate::systems::controls::select::has_enabled_option(self.view(), select))
            .unwrap_or(false);
        let was_details_open = self.dom().nodes[idx as usize].tag == "details"
            && name == "open"
            && crate::systems::controls::panels::expanded(self.view(), idx);
        self.nodes[idx as usize].removed.retain(|removed| removed != name);
        let values = &mut self.nodes[idx as usize].values;
        match values.iter_mut().find(|(slot, _)| slot == name) {
            Some(slot) => slot.1 = value.to_owned(),
            None => values.push((name.to_owned(), value.to_owned())),
        }
        self.invalidate_attribute(idx, name);
        crate::systems::controls::panels::value_changed(self, idx, name, was_details_open);
        crate::systems::controls::split::value_changed(self, idx, name);
        self.nodes[idx as usize].dirty.insert(DirtyFlags::SEMANTICS_DIRTY);
        if (self.dom().nodes[idx as usize].tag == "progress" && matches!(name, "value" | "max"))
            || (self.dom().nodes[idx as usize].tag == "path" && matches!(name, "d" | "stroke-width"))
            || (self.dom().nodes[idx as usize].tag == "img" && name == "src")
            || (self.dom().nodes[idx as usize].tag == "video" && matches!(name, "src" | "poster"))
        {
            self.mark_dirty_slot(idx, DirtyFlags::PAINT_DIRTY);
        }
        self.apply_svg_attribute_invalidation(idx, name);
        if name == crate::popup::authored::TITLE {
            self.sync_tooltip_node(idx);
        }
        if name == "value"
            && let Some(parent) = self.dom.nodes[idx as usize].parent
        {
            let selection = &self.nodes[parent as usize].selection;
            if selection.index.is_some() || !selection.keys.is_empty() {
                self.sync_selection_aria(parent);
            }
        }
        self.relabel_input_button(idx, name);
        crate::systems::controls::picker::attribute_written(self, idx, name, false);
        if let Some(select) = select_owner {
            self.notify_select_option_attribute(idx, select, name, had_enabled);
        }
        true
    }

    /// Lay an `<input>` button out again once `value`, the label it shows as
    /// its own run, changed.
    fn relabel_input_button(&mut self, idx: u32, name: &str) {
        if name != "value"
            || self.dom().nodes[idx as usize].tag != "input"
            || crate::systems::controls::control_kind(self.view(), idx)
                != Some(crate::systems::controls::ControlKind::Button)
        {
            return;
        }
        self.mark_dirty_slot(idx, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
        if !self.inline_layout.manages(idx) && !self.inline_layout.contexts.contains_key(&idx) {
            self.queue_layout_subtree(idx);
            crate::systems::inline_layout::stage_context(self, idx);
        }
    }

    pub(super) fn clear_value_slot(&mut self, idx: u32, name: &str) -> bool {
        let select_owner = crate::systems::controls::select::option_owner(self.view(), idx)
            .or_else(|| crate::systems::controls::select::optgroup_owner(self.view(), idx));
        let had_enabled = select_owner
            .map(|select| crate::systems::controls::select::has_enabled_option(self.view(), select))
            .unwrap_or(false);
        let was_details_open = self.dom().nodes[idx as usize].tag == "details"
            && name == "open"
            && crate::systems::controls::panels::expanded(self.view(), idx);
        let authored = self.dom().nodes[idx as usize].attribute(name).is_some();
        let node = &mut self.nodes[idx as usize];
        let written = node.values.iter().position(|(slot, _)| slot == name);
        let hides_authored = authored && !node.removed.iter().any(|removed| removed == name);
        if written.is_none() && !hides_authored {
            return false;
        }
        if let Some(pos) = written {
            node.values.remove(pos);
        }
        if authored {
            node.removed.push(name.to_owned());
        }
        self.invalidate_attribute(idx, name);
        crate::systems::controls::panels::value_changed(self, idx, name, was_details_open);
        self.nodes[idx as usize].dirty.insert(DirtyFlags::SEMANTICS_DIRTY);
        if self.dom().nodes[idx as usize].tag == "progress" && matches!(name, "value" | "max") {
            self.mark_dirty_slot(idx, DirtyFlags::PAINT_DIRTY);
        }
        self.relabel_input_button(idx, name);
        self.apply_svg_attribute_invalidation(idx, name);
        if name == crate::popup::authored::TITLE {
            self.sync_tooltip_node(idx);
        }
        crate::systems::controls::picker::attribute_written(self, idx, name, true);
        if let Some(select) = select_owner {
            self.notify_select_option_attribute(idx, select, name, had_enabled);
        }
        true
    }

    fn invalidate_attribute(&mut self, idx: u32, name: &str) {
        if acacia_ui_style::cascade::attribute_affects_style(&self.stylesheets, name) {
            self.structural_readers.input_changed(idx);
            self.mark_dirty_slot(idx, DirtyFlags::STYLE_DIRTY);
        }
        // A text field's value is its text, and an element's `dir` decides
        // whether its text counts toward the direction of the elements around
        // it.
        match name {
            "value" if crate::systems::controls::is_text_input(self.view(), idx) => self.text_changed(idx),
            "dir" => {
                if let Some(parent) = self.dom.nodes[idx as usize].parent {
                    self.text_changed(parent);
                }
            }
            _ => {}
        }
        if (matches!(name, "colspan" | "rowspan") && matches!(self.dom.nodes[idx as usize].tag.as_str(), "td" | "th"))
            || (matches!(name, "cols" | "rows") && self.dom.nodes[idx as usize].tag == "textarea")
            || (name == "size" && self.dom.nodes[idx as usize].tag == "input")
        {
            self.mark_dirty_slot(idx, DirtyFlags::LAYOUT_DIRTY);
        }
    }

    fn notify_select_option_attribute(&mut self, idx: u32, select: u32, name: &str, had_enabled: bool) {
        if name == "label" {
            crate::systems::controls::select::sync_display(self, select);
        } else if matches!(name, "value" | "disabled") {
            if self.dom.nodes[idx as usize].tag == "optgroup" && name == "disabled" {
                let children: Vec<u32> = self.dom.nodes[idx as usize].children.clone();
                for child in children {
                    self.mark_dirty_slot(child, DirtyFlags::STYLE_DIRTY);
                }
            }
            crate::systems::controls::select::reconcile_options(self, select, had_enabled);
        }
    }

    fn apply_svg_attribute_invalidation(&mut self, idx: u32, name: &str) {
        let tag = self.dom.nodes[idx as usize].tag.as_str();
        let is_shape = matches!(tag, "circle" | "line" | "rect");
        let is_svg = tag == "svg";
        let is_svg_element = is_svg || is_shape || tag == "path";
        if is_shape {
            if matches!(
                name,
                "cx" | "cy" | "r" | "x1" | "y1" | "x2" | "y2" | "x" | "y" | "width" | "height" | "rx"
            ) {
                self.refresh_svg_shape_path(idx);
                self.mark_dirty_slot(idx, DirtyFlags::PAINT_DIRTY);
            } else if name == "stroke-width" {
                self.mark_dirty_slot(idx, DirtyFlags::PAINT_DIRTY);
            }
        } else if is_svg {
            if name == "viewBox" {
                self.mark_dirty_slot(idx, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
                self.mark_svg_descendants_paint_dirty(idx);
            } else if name == "stroke-width" {
                self.mark_svg_descendants_paint_dirty(idx);
            }
        }
        if is_svg_element && matches!(name, "fill" | "stroke" | "stroke-linecap" | "stroke-linejoin") {
            self.mark_dirty_slot(idx, DirtyFlags::STYLE_DIRTY);
        }
    }

    /// Tell the elements whose automatic direction reads the text at `node`
    /// that it changed: the element holding it and each one around that, up
    /// to the first whose text does not count toward the element around it.
    /// Only the ones whose direction the change flips are restyled.
    pub(super) fn text_changed(&mut self, node: u32) {
        let mut current = if self.dom.nodes[node as usize].is_text() {
            self.dom.nodes[node as usize].parent
        } else {
            Some(node)
        };
        while let Some(element) = current {
            self.structural_readers.text_changed(element);
            if !self.view().text_counts_around(element) {
                break;
            }
            current = self.dom.nodes[element as usize].parent;
        }
    }

    /// Replace the text of an element's writable text slot, reporting whether
    /// it changed.
    ///
    /// An element with element children or several text runs holds no slot: the
    /// write is refused before anything is stored, because there is no single
    /// run it could be. The slot's authored run is where the text goes when the
    /// document holds one; an element authored empty keeps it on itself.
    pub(super) fn write_text_slot(&mut self, element: u32, value: &str) -> Result<bool, UIHandleRefusal> {
        let slot = self.text_slot_of(element).ok_or(UIHandleRefusal::NotWritableText)?;
        if self.view().direct_text_content(element).as_deref() == Some(value) {
            return Ok(false);
        }
        let was_empty = self.view().direct_text_content(element).unwrap_or_default().is_empty();
        let target = slot.text.unwrap_or(element);
        self.nodes[target as usize].text = Some(value.to_owned());
        self.text_changed(element);
        self.mark_dirty_slot(target, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
        self.nodes[element as usize].mark(DirtyFlags::PAINT_DIRTY);
        // A field that stopped being empty stopped showing its placeholder, and
        // that is something rules select on. Only the crossing costs a restyle:
        // text replaced by other text displays the same way.
        if was_empty != value.is_empty() || crate::systems::controls::field_variant::is_numeric(self.view(), element) {
            self.structural_readers.children_changed(element);
            self.structural_readers.input_changed(element);
            self.mark_dirty_slot(element, DirtyFlags::STYLE_DIRTY);
        }
        crate::systems::controls::field_variant::accept_number(self, element, value);
        if slot.text.is_none()
            && !self.inline_layout.manages(element)
            && !self.inline_layout.contexts.contains_key(&element)
            && !crate::systems::controls::is_text_input(self.view(), element)
            && !crate::systems::controls::select::is_select(self.view(), element)
        {
            self.queue_layout_subtree(element);
            crate::systems::inline_layout::stage_context(self, element);
        }
        if let Some(select) = crate::systems::controls::select::option_owner(self.view(), element) {
            crate::systems::controls::select::sync_display(self, select);
        }
        Ok(true)
    }

    /// Add or remove one class on a mounted element, reporting whether it
    /// changed.
    pub(super) fn write_class_slot(&mut self, element: u32, class_name: &str, enabled: bool) -> bool {
        let classes = match self.nodes[element as usize].classes.take() {
            Some(classes) => classes,
            None => self.dom.nodes[element as usize].classes.clone(),
        };
        let mut classes = classes;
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
        self.nodes[element as usize].classes = Some(classes);
        if changed {
            // Restyling computes what the rules this class matches actually
            // cost.
            self.structural_readers.input_changed(element);
            self.mark_dirty_slot(element, DirtyFlags::STYLE_DIRTY);
        }
        changed
    }

    /// Update one compiled inline custom property declaration on `element` to a
    /// finite number, copying the authored declaration list on the first change
    /// and marking only `element` (plus any direct tooltip hint) for restyle.
    pub(crate) fn write_bound_custom_property(&mut self, element: u32, declaration: u32, value: f64) -> bool {
        if !self.is_live(element) || !value.is_finite() {
            return false;
        }
        let decl_idx = declaration as usize;
        let changed = if let Some(inline) = self.nodes[element as usize].inline_style.as_mut() {
            inline
                .get_mut(decl_idx)
                .is_some_and(|decl| decl.set_custom_property_number(value))
        } else {
            let Some(authored) = self.dom.nodes[element as usize].inline_style.get(decl_idx) else {
                return false;
            };
            let mut probe = authored.clone();
            if !probe.set_custom_property_number(value) {
                return false;
            }
            let mut copied = self.dom.nodes[element as usize].inline_style.clone();
            copied[decl_idx] = probe;
            self.nodes[element as usize].inline_style = Some(copied);
            true
        };
        if changed {
            self.nodes[element as usize].style_attribute = std::sync::OnceLock::new();
            self.structural_readers.input_changed(element);
            self.nodes[element as usize].mark(DirtyFlags::STYLE_DIRTY);
            if let Some(hint) = self.nodes[element as usize].tooltip_node
                && self.is_live(hint)
            {
                self.nodes[hint as usize].mark(DirtyFlags::STYLE_DIRTY);
            }
        }
        changed
    }

    /// Write the declarations the engine keeps in an element's `style`
    /// attribute after the ones the document authored, replacing what it wrote
    /// there before, and report whether the attribute changed. The element
    /// restyles and keeps the authored declarations, bound ones included, where
    /// they were.
    pub(crate) fn write_engine_style(&mut self, element: u32, css: &str) -> bool {
        if !self.is_live(element) {
            return false;
        }
        let authored = self.dom.nodes[element as usize].inline_style.len();
        let mut declarations = self.nodes[element as usize]
            .inline_style
            .clone()
            .unwrap_or_else(|| self.dom.nodes[element as usize].inline_style.clone());
        declarations.truncate(authored);
        declarations.extend(acacia_ui_style::parse_inline_style(css));
        if declarations.as_slice()
            == self.nodes[element as usize]
                .inline_style
                .as_deref()
                .unwrap_or(&self.dom.nodes[element as usize].inline_style)
        {
            return false;
        }
        self.nodes[element as usize].inline_style = Some(declarations);
        self.nodes[element as usize].style_attribute = std::sync::OnceLock::new();
        self.structural_readers.input_changed(element);
        self.mark_dirty_slot(element, DirtyFlags::STYLE_DIRTY);
        true
    }

    /// One value of the element `handle` names.
    pub fn value(&self, handle: UIElementId, name: &str) -> Result<Option<&str>, UIHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.view().value(element, name))
    }

    /// Write one value onto the element `handle` names.
    pub fn set_value(&mut self, handle: UIElementId, name: &str, value: &str) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.set_value_slot(element, name, value))
    }

    /// The text of the element `handle` names.
    pub fn read_text(&self, handle: UIElementId) -> Result<Option<String>, UIHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.view().direct_text_content(element))
    }

    /// Replace the text of the writable text slot `handle` names.
    pub fn write_text(&mut self, handle: UIElementId, value: &str) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(handle)?;
        self.write_text_slot(element, value)
    }

    /// Add or remove one class on the element `handle` names.
    pub fn write_class(
        &mut self,
        handle: UIElementId,
        class_name: &str,
        enabled: bool,
    ) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.write_class_slot(element, class_name, enabled))
    }

    /// Whether the element `handle` names has one custom presentation state.
    ///
    /// This is what the presentation `TryGetState` command reads: the state is
    /// the identifier `acacia_ui_style::intern_custom_state` handed out for a
    /// name, so a caller asks about exactly what `:state()` matches.
    pub fn custom_state(&self, handle: UIElementId, state: UIStateId) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.custom_state_at(element, state))
    }

    /// Set or clear one custom presentation state on the element `handle`
    /// names, reporting whether it changed.
    ///
    /// This is what the presentation `TrySetState` command writes.
    pub fn write_custom_state(
        &mut self,
        handle: UIElementId,
        state: UIStateId,
        enabled: bool,
    ) -> Result<bool, UIHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.write_custom_state_slot(element, state, enabled))
    }
}
