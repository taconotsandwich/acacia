use super::{MountedUiInstance, UiHandleRefusal};
use acacia_ui_api::{UiElementId, UiPropertyId, UiPropertyValue};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{
    CssProperty, Declaration, descriptor, presentation_declaration, presentation_material_declaration,
};
use std::sync::Arc;

/// Retains room for one presentation property without writing an override.
#[derive(Clone, Debug)]
pub struct UiStyleReservation(Arc<()>);

/// One property's computed value and original presentation override.
/// Restoring it leaves every other property and the authored document intact.
#[derive(Clone, Debug)]
pub struct UiStyleSnapshot {
    computed: CssProperty,
    presentation: Option<Declaration>,
    immediate: bool,
}

impl UiStyleSnapshot {
    pub fn computed(&self) -> &CssProperty {
        &self.computed
    }
    pub fn presentation(&self) -> Option<&Declaration> {
        self.presentation.as_ref()
    }
}

impl MountedUiInstance {
    pub fn capture_style(
        &self,
        element: UiElementId,
        property: UiPropertyId,
    ) -> Result<UiStyleSnapshot, UiHandleRefusal> {
        let index = self.resolve(element)?;
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        // A row that cannot be read holds no value a capture could write back.
        let computed = longhand
            .computed_declaration(self.style(index))
            .ok_or(UiHandleRefusal::UnsupportedValue)?;
        Ok(UiStyleSnapshot {
            computed,
            immediate: self.nodes[index as usize].immediate_styles.contains(&property),
            presentation: self.nodes[index as usize]
                .presentation
                .iter()
                .rev()
                .find(|declaration| declaration.longhand() == Some(property))
                .cloned(),
        })
    }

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
        let held_by_timeline = node.has_timeline_override(&acacia_ui_api::motion::UiAnimTarget::Longhand(property));
        if node.immediate_styles.contains(&property)
            && let Some(slot) = node
                .presentation
                .iter_mut()
                .find(|declaration| declaration.longhand() == Some(property))
                .and_then(Declaration::presentation_value_mut)
            && let Some(written) = longhand.write_value_into(slot, value, &[])
        {
            let stored = written.map_err(|_| UiHandleRefusal::UnsupportedValue)?;
            let changed = !held_by_timeline && longhand.apply_changed(&mut node.computed_style, slot);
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
        let held_by_timeline =
            self.nodes[index as usize].has_timeline_override(&acacia_ui_api::motion::UiAnimTarget::Longhand(property));
        let changed =
            !held_by_timeline && longhand.apply_changed(&mut self.nodes[index as usize].computed_style, &parsed);
        let stored = self.store_style_at(index, property, Some(presentation_declaration(parsed)), true)?;
        if changed {
            self.mark_dirty_slot(index, longhand.damage().into());
        }
        Ok(changed || stored)
    }

    pub fn restore_style(&mut self, element: UiElementId, snapshot: &UiStyleSnapshot) -> Result<bool, UiHandleRefusal> {
        let index = self.resolve(element)?;
        let property = snapshot.computed.id();
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        let held_by_timeline =
            self.nodes[index as usize].has_timeline_override(&acacia_ui_api::motion::UiAnimTarget::Longhand(property));
        let changed = !held_by_timeline
            && longhand.apply_changed(&mut self.nodes[index as usize].computed_style, &snapshot.computed);
        let stored = self.store_style_at(index, property, snapshot.presentation.clone(), snapshot.immediate)?;
        if changed {
            self.mark_dirty_slot(index, longhand.damage().into());
        }
        Ok(changed || stored)
    }

    pub fn reserve_style(
        &mut self,
        element: UiElementId,
        property: UiPropertyId,
    ) -> Result<UiStyleReservation, UiHandleRefusal> {
        let index = self.resolve(element)?;
        descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        let node = &mut self.nodes[index as usize];
        node.presentation_reservations
            .retain(|(_, lease)| lease.strong_count() != 0);
        if let Some(lease) = node
            .presentation_reservations
            .iter()
            .find_map(|(id, lease)| (*id == property).then(|| lease.upgrade()).flatten())
        {
            return Ok(UiStyleReservation(lease));
        }
        let lease = Arc::new(());
        node.presentation_reservations.push((property, Arc::downgrade(&lease)));
        node.presentation.reserve(node.presentation_reservations.len());
        node.immediate_styles.reserve(node.presentation_reservations.len());
        Ok(UiStyleReservation(lease))
    }

    pub fn style_reservation_is_current(
        &self,
        element: UiElementId,
        property: UiPropertyId,
        lease: &UiStyleReservation,
    ) -> bool {
        self.resolve(element).ok().is_some_and(|index| {
            self.nodes[index as usize]
                .presentation_reservations
                .iter()
                .any(|(id, saved)| *id == property && saved.ptr_eq(&Arc::downgrade(&lease.0)))
        })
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
        if written.is_some()
            && !stored.iter().any(|d| d.longhand() == Some(id))
            && !node
                .presentation_reservations
                .iter()
                .any(|(property, lease)| *property == id && lease.strong_count() != 0)
        {
            // An unrelated presentation writer must leave room for prepared
            // properties that have not activated yet.
            let reserved = node
                .presentation_reservations
                .iter()
                .filter(|(_, lease)| lease.strong_count() != 0)
                .count();
            stored.reserve(reserved + 1);
            node.immediate_styles.reserve(reserved + 1);
        }
        stored.retain(|declaration| declaration.longhand() != Some(id));
        stored.extend(written);
        if immediate {
            if mode_changed {
                node.immediate_styles.push(id);
            }
            let held_by_timeline =
                self.nodes[element as usize].has_timeline_override(&acacia_ui_api::motion::UiAnimTarget::Longhand(id));
            if !held_by_timeline
                && Some(id) == acacia_ui_style::longhand_id("opacity")
                && self.compositor_opacity.remove(&element).is_some()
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

/// Retains room for one custom material property override without writing an override.
#[derive(Clone, Debug)]
pub struct UiMaterialReservation(Arc<()>);

/// One custom material property's computed value and original presentation override.
#[derive(Clone, Debug)]
pub struct UiMaterialSnapshot {
    computed: Option<acacia_value::Value>,
    presentation: Option<Declaration>,
    immediate: bool,
}

impl UiMaterialSnapshot {
    pub fn computed(&self) -> Option<&acacia_value::Value> {
        self.computed.as_ref()
    }
}

impl super::MountedUiInstance {
    /// Capture the current computed value and presentation state of one custom material property.
    pub fn capture_material_property(
        &self,
        element: UiElementId,
        property: &str,
    ) -> Result<UiMaterialSnapshot, UiHandleRefusal> {
        if property.is_empty() {
            return Err(UiHandleRefusal::NotALonghand);
        }
        let index = self.resolve(element)?;
        let node = &self.nodes[index as usize];
        Ok(UiMaterialSnapshot {
            computed: node.computed_style.material_properties.get(property).cloned(),
            immediate: node.holds_material_property(property),
            presentation: node
                .presentation
                .iter()
                .rev()
                .find(|declaration| declaration.value.material_property() == Some(property))
                .cloned(),
        })
    }

    /// Reserve storage for a custom material property without modifying its computed value.
    pub fn reserve_material_property(
        &mut self,
        element: UiElementId,
        property: &str,
    ) -> Result<UiMaterialReservation, UiHandleRefusal> {
        if property.is_empty() {
            return Err(UiHandleRefusal::NotALonghand);
        }
        let index = self.resolve(element)?;
        let node = &mut self.nodes[index as usize];
        node.material_property_reservations
            .retain(|(_, lease)| lease.strong_count() != 0);
        if let Some(lease) = node
            .material_property_reservations
            .iter()
            .find_map(|(name, lease)| (name == property).then(|| lease.upgrade()).flatten())
        {
            return Ok(UiMaterialReservation(lease));
        }
        let lease = Arc::new(());
        node.material_property_reservations
            .push((property.to_owned(), Arc::downgrade(&lease)));
        node.computed_style.material_properties.reserve_slot(property);
        if !node
            .immediate_material_properties
            .iter()
            .any(|entry| entry.property == property)
        {
            node.immediate_material_properties
                .push(super::node::ImmediateMaterialOverride {
                    property: property.to_owned(),
                    active_value: None,
                });
        }
        node.presentation.reserve(node.material_property_reservations.len());
        Ok(UiMaterialReservation(lease))
    }

    /// Whether `lease` is still an active reservation on `element` for `property`.
    pub fn material_reservation_is_current(
        &self,
        element: UiElementId,
        property: &str,
        lease: &UiMaterialReservation,
    ) -> bool {
        self.resolve(element).ok().is_some_and(|index| {
            self.nodes[index as usize]
                .material_property_reservations
                .iter()
                .any(|(name, saved)| name == property && saved.ptr_eq(&Arc::downgrade(&lease.0)))
        })
    }

    /// Write one custom material property immediately without triggering a CSS cascade,
    /// retaining it as an immediate override (zero allocations once reserved).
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
        let held_by_timeline = node.has_material_timeline_override(property);
        let computed_changed =
            !held_by_timeline && node.computed_style.material_properties.get(property) != Some(&value);
        if computed_changed {
            node.computed_style.material_properties.insert_in_place(property, value);
            self.mark_dirty_slot(index, DirtyFlags::PAINT_DIRTY);
        }
        Ok(computed_changed || mode_changed)
    }

    /// Restore a previously captured custom material property snapshot.
    pub fn restore_material_property(
        &mut self,
        element: UiElementId,
        property: &str,
        snapshot: &UiMaterialSnapshot,
    ) -> Result<bool, UiHandleRefusal> {
        if property.is_empty() {
            return Err(UiHandleRefusal::NotALonghand);
        }
        let index = self.resolve(element)?;
        let node = &mut self.nodes[index as usize];
        let mut mode_changed = false;
        if let Some(entry) = node
            .immediate_material_properties
            .iter_mut()
            .find(|entry| entry.property == property)
        {
            let next_active = snapshot.immediate.then(|| snapshot.computed.clone()).flatten();
            mode_changed = entry.active_value != next_active;
            entry.active_value = next_active;
        } else if snapshot.immediate {
            node.immediate_material_properties
                .push(super::node::ImmediateMaterialOverride {
                    property: property.to_owned(),
                    active_value: snapshot.computed.clone(),
                });
            mode_changed = true;
        }
        let held_by_timeline = node.has_material_timeline_override(property);
        let computed_changed =
            !held_by_timeline && node.computed_style.material_properties.get(property) != snapshot.computed.as_ref();
        if computed_changed {
            match &snapshot.computed {
                Some(target) => {
                    node.computed_style
                        .material_properties
                        .insert_in_place(property, target.clone());
                }
                None => {
                    node.computed_style.material_properties.remove(property);
                }
            }
        }
        let current_pres = node
            .presentation
            .iter()
            .rev()
            .find(|d| d.value.material_property() == Some(property));
        let pres_changed = if current_pres == snapshot.presentation.as_ref() {
            false
        } else {
            let saved_value = snapshot.presentation.as_ref().and_then(|decl| {
                let mut style = acacia_ui_style::ComputedStyle::default();
                decl.value
                    .apply_to_style(
                        &acacia_ui_style::CustomProperties::none(),
                        &Default::default(),
                        &mut style,
                    )
                    .ok()?;
                style.material_properties.remove(property)
            });
            self.store_presentation_material_at(index, property, saved_value, false)?
        };
        if computed_changed {
            self.mark_dirty_slot(index, DirtyFlags::PAINT_DIRTY);
        }
        Ok(computed_changed || mode_changed || pres_changed)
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
        if let Some(node) = self.nodes.get_mut(element as usize)
            && let Some(entry) = node
                .immediate_material_properties
                .iter_mut()
                .find(|entry| entry.property == property)
        {
            entry.active_value = None;
        }
        self.store_presentation_material_at(element, property, None, true)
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
