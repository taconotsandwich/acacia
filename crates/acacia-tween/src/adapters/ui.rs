mod values;

use crate::{TweenError, TweenOutcome, TweenTarget, TweenType, TweenValue, TweenValueKind};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UiElementId, UiPropertyId};
use acacia_ui_mount::{
    MountedUiInstance, UICanvas, UiDocumentStore, UiStyleReservation, UiStyleSnapshot,
};
use std::sync::Mutex;

fn binding<T: TweenType>(
    canvas: Entity,
    element: UiElementId,
    property: UiPropertyId,
) -> Result<TweenTarget<T>, TweenError> {
    if canvas.generation() == 0
        || element.slot == 0
        || element.generation == 0
        || element.reserved != acacia_ui_api::UiReserved32::ZERO
    {
        return Err(TweenError::MissingBinding);
    }
    if property.get() == 0 {
        return Err(TweenError::MissingBinding);
    }
    Ok(TweenTarget::adapter(super::AdapterTarget::Ui {
        entity: (u64::from(canvas.generation()) << 32) | u64::from(canvas.index()),
        slot: element.slot,
        generation: element.generation,
        property: property.get(),
    }))
}
impl TweenTarget<f32> {
    /// Numeric UI longhand. Lengths use logical pixels; angles use radians.
    /// Scalar scale captures X and writes both axes. Each UI longhand is one
    /// ownership unit, including when accessed through an axis target.
    pub fn ui_float(
        canvas: Entity,
        element: UiElementId,
        property: UiPropertyId,
    ) -> Result<Self, TweenError> {
        binding(canvas, element, property)
    }
}
impl TweenTarget<glam::Vec2> {
    /// Two-axis UI position in logical pixels, or a unitless two-axis scale.
    pub fn ui_vector2(
        canvas: Entity,
        element: UiElementId,
        property: UiPropertyId,
    ) -> Result<Self, TweenError> {
        binding(canvas, element, property)
    }
}
impl<T: crate::TweenRgba> TweenTarget<T> {
    /// UI color in linear RGBA, including alpha.
    pub fn ui_color(
        canvas: Entity,
        element: UiElementId,
        property: UiPropertyId,
    ) -> Result<Self, TweenError> {
        binding(canvas, element, property)
    }
}

#[derive(Debug)]
pub(crate) struct UiTarget {
    pub(super) entity: Entity,
    element: UiElementId,
    property: UiPropertyId,
    shape: values::Shape,
    reservation: Option<UiStyleReservation>,
    restoration: Option<Box<Mutex<UiStyleSnapshot>>>,
}
impl UiTarget {
    pub(super) fn resolve(
        world: &World,
        entity: u64,
        slot: u64,
        generation: u32,
        property: u32,
        kind: TweenValueKind,
    ) -> Result<Self, TweenError> {
        let target = Self {
            entity: Entity::new(entity as u32, (entity >> 32) as u32),
            element: UiElementId::new(slot, generation),
            property: UiPropertyId::new(property),
            shape: values::Shape::resolve(UiPropertyId::new(property), kind)?,
            reservation: None,
            restoration: None,
        };
        target
            .check(world)
            .map_err(|_| TweenError::MissingBinding)?;
        Ok(target)
    }
    fn validate<'a>(
        &self,
        world: &'a World,
    ) -> Result<acacia_ecs::Borrow<'a, UiDocumentStore>, TweenOutcome> {
        if !world.is_alive(self.entity) {
            return Err(TweenOutcome::TargetDestroyed);
        }
        if world.get_component::<UICanvas>(self.entity).is_none() {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let store = world
            .get_resource::<UiDocumentStore>()
            .ok_or(TweenOutcome::BindingInvalidated)?;
        let state = store
            .get(self.entity)
            .ok_or(TweenOutcome::TargetDestroyed)?;
        state
            .resolve(self.element)
            .map_err(|_| TweenOutcome::TargetDestroyed)?;
        if self
            .reservation
            .as_ref()
            .is_some_and(|r| !state.style_reservation_is_current(self.element, self.property, r))
        {
            return Err(TweenOutcome::BindingInvalidated);
        }
        Ok(store)
    }
    pub(super) fn check(&self, world: &World) -> Result<(), TweenOutcome> {
        self.validate(world).map(|_| ())
    }
    pub(super) fn read(&self, world: &World) -> Result<TweenValue, TweenOutcome> {
        let store = self.validate(world)?;
        let state = store
            .get(self.entity)
            .ok_or(TweenOutcome::TargetDestroyed)?;
        let metrics = world.get_resource::<acacia_ui_paint::UiImageMetrics>();
        let value = self
            .shape
            .read(state, self.element, self.property, metrics.as_deref());
        // Restoration uses the full CSS snapshot, including keywords and units.
        // Its numeric token is never sampled or written into a computed style.
        value
            .or_else(|| {
                self.restoration
                    .as_ref()
                    .map(|_| self.shape.restoration_token())
            })
            .and_then(TweenValue::validated)
            .ok_or(TweenOutcome::BindingInvalidated)
    }
    pub(super) fn accepts(&self, value: TweenValue) -> bool {
        (!matches!(value, TweenValue::Vec4(v) if v.min_element() < 0. || v.max_element() > 1.))
            && self.shape.declaration(self.property, value).is_some()
    }
    pub(super) fn write(&self, world: &mut World, value: TweenValue) -> Result<(), TweenOutcome> {
        drop(self.validate(world)?);
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(TweenOutcome::BindingInvalidated)?;
        let state = store
            .get_mut(self.entity)
            .ok_or(TweenOutcome::TargetDestroyed)?;
        if let Some(saved) = &self.restoration {
            state.restore_style(
                self.element,
                &saved.lock().unwrap_or_else(|p| p.into_inner()),
            )
        } else {
            let parsed = self
                .shape
                .sampled_declaration(self.property, value)
                .ok_or(TweenOutcome::BindingInvalidated)?;
            state.write_parsed_style_now(self.element, parsed)
        }
        .map(|_| ())
        .map_err(|_| TweenOutcome::BindingInvalidated)
    }
    pub(super) fn prepare(&mut self, world: &mut World) -> Result<(), TweenError> {
        self.check(world).map_err(|_| TweenError::MissingBinding)?;
        self.reservation = Some(
            world
                .get_resource_mut::<UiDocumentStore>()
                .ok_or(TweenError::MissingBinding)?
                .get_mut(self.entity)
                .ok_or(TweenError::MissingBinding)?
                .reserve_style(self.element, self.property)
                .map_err(|_| TweenError::MissingBinding)?,
        );
        Ok(())
    }
    fn snapshot(&self, world: &World) -> Option<UiStyleSnapshot> {
        world
            .get_resource::<UiDocumentStore>()?
            .get(self.entity)?
            .capture_style(self.element, self.property)
            .ok()
    }
    pub(super) fn restore_physical_field(&mut self, world: &World) {
        self.restoration = self
            .snapshot(world)
            .map(|snapshot| Box::new(Mutex::new(snapshot)));
    }
    pub(super) fn capture_restoration(&self, world: &World) {
        if let (Some(saved), Some(snapshot)) = (&self.restoration, self.snapshot(world)) {
            *saved.lock().unwrap_or_else(|p| p.into_inner()) = snapshot;
        }
    }
    pub(super) fn resource_range(&self) -> (u8, u128, u64, u64) {
        (
            1,
            (u128::from(self.element.generation) << 64) | u128::from(self.element.slot),
            u64::from(self.property.get()) * 16,
            16,
        )
    }
}
