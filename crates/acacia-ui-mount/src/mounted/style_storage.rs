use super::{MountedUiInstance, UiHandleRefusal};
use acacia_ui_api::{UiElementId, UiPropertyId, UiPropertyValue};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{
    CssProperty, Declaration, descriptor, presentation_declaration, presentation_material_declaration,
};

impl MountedUiInstance {
    /// Apply a canonical presentation value immediately and retain it for the
    /// next cascade. Geometry and paint damage still run through normal passes.
    ///
    /// A value written over an immediate override of the same longhand is
    /// written into that override, so a list value keeps the storage it has.
    pub fn write_style_now(
        &mut self,
        element: UiElementId,
        property: UiPropertyId,
        value: &UiPropertyValue,
    ) -> Result<bool, UiHandleRefusal> {
        let index = self.resolve(element)?;
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        let node = &mut self.nodes[index as usize];
        if node.immediate_styles.contains(&property)
            && let Some(slot) = node
                .presentation
                .iter_mut()
                .find(|declaration| declaration.longhand() == Some(property))
                .and_then(Declaration::presentation_value_mut)
            && let Some(written) = longhand.write_value_into(slot, value, &[])
        {
            let stored = written.map_err(|_| UiHandleRefusal::UnsupportedValue)?;
            let changed = longhand.apply_changed(&mut node.computed_style, slot);
            if changed {
                self.mark_dirty_slot(index, longhand.damage().into());
            }
            if stored {
                self.mark_dirty_slot(index, DirtyFlags::STYLE_DIRTY);
            }
            return Ok(changed || stored);
        }
        let parsed = longhand
            .declaration_from_value(value, &[])
            .map_err(|_| UiHandleRefusal::UnsupportedValue)?;
        self.write_parsed_style_now(element, parsed)
    }

    /// Write a native declaration that has already passed its property grammar.
    pub fn write_parsed_style_now(
        &mut self,
        element: UiElementId,
        parsed: CssProperty,
    ) -> Result<bool, UiHandleRefusal> {
        let index = self.resolve(element)?;
        let property = parsed.id();
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        let changed = longhand.apply_changed(&mut self.nodes[index as usize].computed_style, &parsed);
        let stored = self.store_style_at(index, property, Some(presentation_declaration(parsed)), true)?;
        if changed {
            self.mark_dirty_slot(index, longhand.damage().into());
        }
        Ok(changed || stored)
    }

    /// Write one canonical longhand onto a mounted element, as if the author
    /// had written it inline, reporting whether it changed.
    ///
    /// The value is canonical data, not text: the longhand's own registry row
    /// says which payload kinds and which keywords it takes, and a value it
    /// does not take is refused here rather than stored and dropped later.
    /// Nothing is parsed, so a runtime override can never read a custom
    /// property or a unit whose meaning depends on the element -- what a
    /// caller writes is what the cascade resolves.
    ///
    /// `arena` holds the bytes any reference in `value` points into.
    pub(super) fn write_style_slot(
        &mut self,
        element: u32,
        property: UiPropertyId,
        value: &UiPropertyValue,
        arena: &[u8],
    ) -> Result<bool, UiHandleRefusal> {
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        // A payload of the wrong kind and a keyword this longhand does not
        // accept are the same answer to the caller: the value is not one this
        // longhand takes.
        let parsed = longhand
            .declaration_from_value(value, arena)
            .map_err(|_| UiHandleRefusal::UnsupportedValue)?;
        self.store_style_at(element, longhand.id(), Some(presentation_declaration(parsed)), false)
    }

    /// Clear one canonical longhand's runtime override, handing it back to the
    /// cascade and reporting whether it changed.
    pub(super) fn clear_style_slot(&mut self, element: u32, property: UiPropertyId) -> Result<bool, UiHandleRefusal> {
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        self.store_style_at(element, longhand.id(), None, false)
    }

    /// Replace what this element overrides for one longhand.
    fn store_style_at(
        &mut self,
        element: u32,
        id: UiPropertyId,
        written: Option<Declaration>,
        immediate: bool,
    ) -> Result<bool, UiHandleRefusal> {
        let node = self.nodes.get_mut(element as usize).ok_or(UiHandleRefusal::Stale)?;
        let mode_changed = node.immediate_styles.contains(&id) != immediate;
        let stored = &mut node.presentation;
        if !mode_changed
            && stored
                .iter()
                .filter(|declaration| declaration.longhand() == Some(id))
                .eq(written.iter())
        {
            return Ok(false);
        }
        stored.retain(|declaration| declaration.longhand() != Some(id));
        stored.extend(written);
        if immediate {
            if mode_changed {
                node.immediate_styles.push(id);
            }
            if Some(id) == acacia_ui_style::longhand_id("opacity") && self.compositor_opacity.remove(&element).is_some()
            {
                self.nodes[element as usize].mark(DirtyFlags::PAINT_DIRTY);
            }
        } else {
            node.immediate_styles.retain(|property| *property != id);
        }
        // Restyling computes what this override actually costs from the
        // longhand's own damage; nothing here decides that.
        self.mark_dirty_slot(element, DirtyFlags::STYLE_DIRTY);
        Ok(true)
    }
}

impl super::MountedUiInstance {
    /// Write one custom material property immediately without triggering a CSS cascade,
    /// retaining it as an immediate override.
    pub fn write_material_property_now(
        &mut self,
        element: UiElementId,
        property: &str,
        value: acacia_value::Value,
    ) -> Result<bool, UiHandleRefusal> {
        if property.is_empty() {
            return Err(UiHandleRefusal::NotALonghand);
        }
        if !value.is_finite() {
            return Err(UiHandleRefusal::UnsupportedValue);
        }
        let index = self.resolve(element)?;
        let node = &mut self.nodes[index as usize];
        let mode_changed = if let Some(entry) = node
            .immediate_material_properties
            .iter_mut()
            .find(|entry| entry.property == property)
        {
            let was_inactive = entry.active_value.is_none();
            entry.active_value = Some(value.clone());
            was_inactive
        } else {
            node.immediate_material_properties
                .push(super::node::ImmediateMaterialOverride {
                    property: property.to_owned(),
                    active_value: Some(value.clone()),
                });
            true
        };
        let computed_changed = node.computed_style.material_properties.get(property) != Some(&value);
        if computed_changed {
            node.computed_style.material_properties.insert_in_place(property, value);
            self.mark_dirty_slot(index, DirtyFlags::PAINT_DIRTY);
        }
        Ok(computed_changed || mode_changed)
    }

    /// Write one custom material property override on `element`, queueing a restyle.
    pub(super) fn write_material_property_slot(
        &mut self,
        element: u32,
        property: &str,
        value: acacia_value::Value,
    ) -> Result<bool, UiHandleRefusal> {
        if property.is_empty() {
            return Err(UiHandleRefusal::NotALonghand);
        }
        if !value.is_finite() {
            return Err(UiHandleRefusal::UnsupportedValue);
        }
        if let Some(node) = self.nodes.get_mut(element as usize)
            && let Some(entry) = node
                .immediate_material_properties
                .iter_mut()
                .find(|entry| entry.property == property)
        {
            entry.active_value = None;
        }
        self.store_presentation_material_at(element, property, Some(value), true)
    }

    /// Clear one custom material property's runtime override on `element`, queueing a restyle.
    pub(super) fn clear_material_property_slot(
        &mut self,
        element: u32,
        property: &str,
    ) -> Result<bool, UiHandleRefusal> {
        if property.is_empty() {
            return Err(UiHandleRefusal::NotALonghand);
        }
        let mut released_immediate = false;
        if let Some(node) = self.nodes.get_mut(element as usize)
            && let Some(entry) = node
                .immediate_material_properties
                .iter_mut()
                .find(|entry| entry.property == property)
        {
            released_immediate = entry.active_value.take().is_some();
        }
        let stored_changed = self.store_presentation_material_at(element, property, None, true)?;
        if released_immediate && !stored_changed {
            self.mark_dirty_slot(element, DirtyFlags::STYLE_DIRTY);
        }
        Ok(stored_changed || released_immediate)
    }

    fn store_presentation_material_at(
        &mut self,
        element: u32,
        property: &str,
        written: Option<acacia_value::Value>,
        mark_style_dirty: bool,
    ) -> Result<bool, UiHandleRefusal> {
        let node = self.nodes.get_mut(element as usize).ok_or(UiHandleRefusal::Stale)?;
        let existing_pos = node
            .presentation
            .iter()
            .position(|decl| decl.value.material_property() == Some(property));

        let changed = match (existing_pos, written) {
            (Some(pos), Some(val)) => node.presentation[pos].value.set_material_value_in_place(val),
            (None, Some(val)) => {
                node.presentation.push(presentation_material_declaration(property, val));
                true
            }
            (Some(pos), None) => {
                node.presentation.remove(pos);
                true
            }
            (None, None) => false,
        };
        if !changed {
            return Ok(false);
        }
        if mark_style_dirty {
            self.mark_dirty_slot(element, DirtyFlags::STYLE_DIRTY);
        }
        Ok(true)
    }
}
