use super::{MountedUiInstance, UiHandleRefusal};
use acacia_ui_api::{UiElementId, UiPropertyId, UiPropertyValue};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{CssProperty, Declaration, descriptor, presentation_declaration};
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
            immediate: self.nodes[index as usize]
                .immediate_styles
                .contains(&property),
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
    pub fn write_style_now(
        &mut self,
        element: UiElementId,
        property: UiPropertyId,
        value: &UiPropertyValue,
    ) -> Result<bool, UiHandleRefusal> {
        self.resolve(element)?;
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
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
        let before = longhand.computed_declaration(self.style(index));
        longhand.apply(&mut self.nodes[index as usize].computed_style, &parsed);
        let changed = before != longhand.computed_declaration(self.style(index));
        let stored = self.store_style_at(
            index,
            property,
            Some(presentation_declaration(parsed)),
            true,
        )?;
        if changed {
            self.mark_dirty(index, longhand.damage().into());
        }
        Ok(changed || stored)
    }

    pub fn restore_style(
        &mut self,
        element: UiElementId,
        snapshot: &UiStyleSnapshot,
    ) -> Result<bool, UiHandleRefusal> {
        let index = self.resolve(element)?;
        let property = snapshot.computed.id();
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        let before = longhand.computed_declaration(self.style(index));
        longhand.apply(
            &mut self.nodes[index as usize].computed_style,
            &snapshot.computed,
        );
        let changed = before.as_ref() != Some(&snapshot.computed);
        let stored = self.store_style_at(
            index,
            property,
            snapshot.presentation.clone(),
            snapshot.immediate,
        )?;
        if changed {
            self.mark_dirty(index, longhand.damage().into());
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
        node.presentation_reservations
            .push((property, Arc::downgrade(&lease)));
        node.presentation
            .reserve(node.presentation_reservations.len());
        node.immediate_styles
            .reserve(node.presentation_reservations.len());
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
    pub fn write_style_at(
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
        self.store_style_at(
            element,
            longhand.id(),
            Some(presentation_declaration(parsed)),
            false,
        )
    }

    /// Clear one canonical longhand's runtime override, handing it back to the
    /// cascade and reporting whether it changed.
    pub fn clear_style_at(
        &mut self,
        element: u32,
        property: UiPropertyId,
    ) -> Result<bool, UiHandleRefusal> {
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
        let node = self
            .nodes
            .get_mut(element as usize)
            .ok_or(UiHandleRefusal::Stale)?;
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
            if Some(id) == acacia_ui_style::longhand_id("opacity")
                && self.compositor_opacity.remove(&element).is_some()
            {
                self.nodes[element as usize].mark(DirtyFlags::PAINT_DIRTY);
            }
        } else {
            node.immediate_styles.retain(|property| *property != id);
        }
        // Restyling computes what this override actually costs from the
        // longhand's own damage; nothing here decides that.
        self.mark_dirty(element, DirtyFlags::STYLE_DIRTY);
        Ok(true)
    }
}
