mod values;

use crate::{TweenError, TweenOutcome, TweenTarget, TweenType, value_ops};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UiElementId, UiPropertyId};
use acacia_ui_mount::{
    MountedUiInstance, UICanvas, UiDocumentStore, UiMaterialReservation, UiMaterialSnapshot, UiStyleReservation,
    UiStyleSnapshot,
};
use acacia_value::{Value, ValueShape};

fn valid_ui_ids(canvas: Entity, element: UiElementId) -> bool {
    canvas.generation() != 0
        && element.slot != 0
        && element.generation != 0
        && element.reserved == acacia_ui_api::UiReserved32::ZERO
}

fn packed_entity(canvas: Entity) -> u64 {
    (u64::from(canvas.generation()) << 32) | u64::from(canvas.index())
}

fn binding<T: TweenType>(
    canvas: Entity,
    element: UiElementId,
    property: UiPropertyId,
) -> Result<TweenTarget<T>, TweenError> {
    if !valid_ui_ids(canvas, element) || property.get() == 0 {
        return Err(TweenError::MissingBinding);
    }
    Ok(TweenTarget::adapter(super::AdapterTarget::Ui {
        entity: packed_entity(canvas),
        slot: element.slot,
        generation: element.generation,
        property: property.get(),
    }))
}

fn material_binding<T: TweenType>(
    canvas: Entity,
    element: UiElementId,
    property: &str,
) -> Result<TweenTarget<T>, TweenError> {
    if !valid_ui_ids(canvas, element) || property.trim().is_empty() {
        return Err(TweenError::MissingBinding);
    }
    Ok(TweenTarget::adapter(super::AdapterTarget::UiMaterial {
        entity: packed_entity(canvas),
        slot: element.slot,
        generation: element.generation,
        parameter: property.to_owned(),
    }))
}

fn validate_ui_element<'a>(
    world: &'a World,
    entity: Entity,
    element: UiElementId,
) -> Result<acacia_ecs::Borrow<'a, UiDocumentStore>, TweenOutcome> {
    if !world.is_alive(entity) {
        return Err(TweenOutcome::TargetDestroyed);
    }
    if world.get_component::<UICanvas>(entity).is_none() {
        return Err(TweenOutcome::BindingInvalidated);
    }
    let store = world
        .get_resource::<UiDocumentStore>()
        .ok_or(TweenOutcome::BindingInvalidated)?;
    let state = store.get(entity).ok_or(TweenOutcome::TargetDestroyed)?;
    state.resolve(element).map_err(|_| TweenOutcome::TargetDestroyed)?;
    Ok(store)
}
impl TweenTarget<f32> {
    /// Numeric UI longhand. Lengths use logical pixels; angles use radians.
    /// Scalar scale captures X and writes both axes. Each UI longhand is one
    /// ownership unit, including when accessed through an axis target.
    pub fn ui_float(canvas: Entity, element: UiElementId, property: UiPropertyId) -> Result<Self, TweenError> {
        binding(canvas, element, property)
    }

    /// Scalar custom UI material property on `element`.
    pub fn ui_material_float(canvas: Entity, element: UiElementId, property: &str) -> Result<Self, TweenError> {
        material_binding(canvas, element, property)
    }
}
impl TweenTarget<glam::Vec2> {
    /// Two-axis UI position in logical pixels, or a unitless two-axis scale.
    pub fn ui_vector2(canvas: Entity, element: UiElementId, property: UiPropertyId) -> Result<Self, TweenError> {
        binding(canvas, element, property)
    }

    /// Two-component custom UI material property on `element`.
    pub fn ui_material_vector2(canvas: Entity, element: UiElementId, property: &str) -> Result<Self, TweenError> {
        material_binding(canvas, element, property)
    }
}
impl TweenTarget<glam::Vec3> {
    /// Three-component custom UI material property on `element`.
    pub fn ui_material_vector3(canvas: Entity, element: UiElementId, property: &str) -> Result<Self, TweenError> {
        material_binding(canvas, element, property)
    }
}
impl TweenTarget<glam::Vec4> {
    /// Four-component custom UI material property on `element`.
    pub fn ui_material_vector4(canvas: Entity, element: UiElementId, property: &str) -> Result<Self, TweenError> {
        material_binding(canvas, element, property)
    }
}
impl<T: crate::TweenRgba> TweenTarget<T> {
    /// UI color in linear RGBA, including alpha.
    pub fn ui_color(canvas: Entity, element: UiElementId, property: UiPropertyId) -> Result<Self, TweenError> {
        binding(canvas, element, property)
    }

    /// Custom UI material color property on `element`.
    pub fn ui_material_color(canvas: Entity, element: UiElementId, property: &str) -> Result<Self, TweenError> {
        material_binding(canvas, element, property)
    }
}

#[derive(Debug)]
pub(crate) struct UiTarget {
    pub(super) entity: Entity,
    element: UiElementId,
    property: UiPropertyId,
    shape: values::Shape,
    reservation: Option<UiStyleReservation>,
    restoration: Option<Box<UiStyleSnapshot>>,
}
impl UiTarget {
    pub(super) fn resolve(
        world: &World,
        entity: u64,
        slot: u64,
        generation: u32,
        property: u32,
        shape: ValueShape,
    ) -> Result<Self, TweenError> {
        let target = Self {
            entity: Entity::new(entity as u32, (entity >> 32) as u32),
            element: UiElementId::new(slot, generation),
            property: UiPropertyId::new(property),
            shape: values::Shape::resolve(UiPropertyId::new(property), shape)?,
            reservation: None,
            restoration: None,
        };
        target.check(world).map_err(|_| TweenError::MissingBinding)?;
        Ok(target)
    }
    fn validate<'a>(&self, world: &'a World) -> Result<acacia_ecs::Borrow<'a, UiDocumentStore>, TweenOutcome> {
        let store = validate_ui_element(world, self.entity, self.element)?;
        if let Some(r) = self.reservation.as_ref()
            && !store
                .get(self.entity)
                .is_some_and(|state| state.style_reservation_is_current(self.element, self.property, r))
        {
            return Err(TweenOutcome::BindingInvalidated);
        }
        Ok(store)
    }
    pub(super) fn check(&self, world: &World) -> Result<(), TweenOutcome> {
        self.validate(world).map(|_| ())
    }
    pub(super) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        let store = self.validate(world)?;
        let state = store.get(self.entity).ok_or(TweenOutcome::TargetDestroyed)?;
        let metrics = world.get_resource::<acacia_ui_paint::UiImageMetrics>();
        let value = self.shape.read(state, self.element, self.property, metrics.as_deref());
        // Restoration uses the full CSS snapshot, including keywords and units.
        // Its numeric token is never sampled or written into a computed style.
        value
            .or_else(|| self.restoration.as_ref().map(|_| self.shape.restoration_token()))
            .and_then(value_ops::validated)
            .ok_or(TweenOutcome::BindingInvalidated)
    }
    pub(super) fn accepts(&self, value: Value) -> bool {
        (!matches!(value, Value::Vec4(v) if v.min_element() < 0. || v.max_element() > 1.))
            && self.shape.declaration(self.property, value).is_some()
    }
    pub(super) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        drop(self.validate(world)?);
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(TweenOutcome::BindingInvalidated)?;
        let state = store.get_mut(self.entity).ok_or(TweenOutcome::TargetDestroyed)?;
        if let Some(saved) = &self.restoration {
            state.restore_style(self.element, saved)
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
        self.restoration = self.snapshot(world).map(Box::new);
    }
    pub(super) fn capture_restoration(&mut self, world: &World) {
        if let Some(snapshot) = self.snapshot(world)
            && let Some(saved) = &mut self.restoration
        {
            **saved = snapshot;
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

#[derive(Debug)]
pub(crate) struct UiMaterialTarget {
    pub(super) entity: Entity,
    element: UiElementId,
    parameter: String,
    shape: ValueShape,
    stored_is_color: bool,
    reservation: Option<UiMaterialReservation>,
    restoration: Option<Box<UiMaterialSnapshot>>,
}

impl UiMaterialTarget {
    pub(super) fn resolve(
        world: &World,
        entity: u64,
        slot: u64,
        generation: u32,
        parameter: &str,
        shape: ValueShape,
    ) -> Result<Self, TweenError> {
        if parameter.trim().is_empty()
            || !matches!(
                shape,
                ValueShape::Float | ValueShape::Vec2 | ValueShape::Vec3 | ValueShape::Vec4 | ValueShape::Color
            )
        {
            return Err(TweenError::TypeMismatch);
        }
        let entity = Entity::new(entity as u32, (entity >> 32) as u32);
        let element = UiElementId::new(slot, generation);
        let store = validate_ui_element(world, entity, element).map_err(|_| TweenError::MissingBinding)?;
        let state = store.get(entity).ok_or(TweenError::MissingBinding)?;
        let index = state.resolve(element).map_err(|_| TweenError::MissingBinding)?;
        let current = state
            .material_property_in_world(index, world, parameter)
            .ok_or(TweenError::MissingBinding)?;
        let stored_is_color = match (shape, &current) {
            (ValueShape::Float, Value::Float(_)) => false,
            (ValueShape::Vec2, Value::Vec2(_)) => false,
            (ValueShape::Vec3, Value::Vec3(_)) => false,
            (ValueShape::Vec4, Value::Vec4(_)) => false,
            (ValueShape::Vec4, Value::Color(_)) | (ValueShape::Color, Value::Color(_)) => true,
            (ValueShape::Color, Value::Vec4(_)) => false,
            _ => return Err(TweenError::TypeMismatch),
        };
        Ok(Self {
            entity,
            element,
            parameter: parameter.to_owned(),
            shape,
            stored_is_color,
            reservation: None,
            restoration: None,
        })
    }

    fn validate<'a>(&self, world: &'a World) -> Result<acacia_ecs::Borrow<'a, UiDocumentStore>, TweenOutcome> {
        let store = validate_ui_element(world, self.entity, self.element)?;
        if let Some(r) = self.reservation.as_ref()
            && !store
                .get(self.entity)
                .is_some_and(|state| state.material_reservation_is_current(self.element, &self.parameter, r))
        {
            return Err(TweenOutcome::BindingInvalidated);
        }
        Ok(store)
    }

    pub(super) fn check(&self, world: &World) -> Result<(), TweenOutcome> {
        self.validate(world).map(|_| ())
    }

    pub(super) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        let store = self.validate(world)?;
        let state = store.get(self.entity).ok_or(TweenOutcome::TargetDestroyed)?;
        let index = state.resolve(self.element).map_err(|_| TweenOutcome::TargetDestroyed)?;
        let current = state
            .material_property_in_world(index, world, &self.parameter)
            .or_else(|| self.restoration.as_ref().map(|_| Value::default_for(self.shape)))
            .ok_or(TweenOutcome::BindingInvalidated)?;
        let converted = match (self.shape, current) {
            (ValueShape::Float, Value::Float(v)) => Value::Float(v),
            (ValueShape::Vec2, Value::Vec2(v)) => Value::Vec2(v),
            (ValueShape::Vec3, Value::Vec3(v)) => Value::Vec3(v),
            (ValueShape::Vec4, Value::Vec4(v)) => Value::Vec4(v),
            (ValueShape::Vec4, Value::Color(c)) => {
                Value::Vec4(acacia_ui_paint::srgb_to_linear([c.r, c.g, c.b, c.a]).into())
            }
            (ValueShape::Color, Value::Color(c)) => Value::Color(c),
            (ValueShape::Color, Value::Vec4(v)) => Value::Color(acacia_core::Color::new(v.x, v.y, v.z, v.w)),
            _ => return Err(TweenOutcome::BindingInvalidated),
        };
        value_ops::validated(converted).ok_or(TweenOutcome::BindingInvalidated)
    }

    pub(super) fn accepts(&self, value: Value) -> bool {
        value.shape() == self.shape
            && value_ops::validated(value.clone()).is_some()
            && !(self.shape == ValueShape::Vec4
                && self.stored_is_color
                && matches!(value, Value::Vec4(v) if v.min_element() < 0. || v.max_element() > 1.))
    }

    pub(super) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        drop(self.validate(world)?);
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(TweenOutcome::BindingInvalidated)?;
        let state = store.get_mut(self.entity).ok_or(TweenOutcome::TargetDestroyed)?;
        if let Some(saved) = &self.restoration {
            state
                .restore_material_property(self.element, &self.parameter, saved)
                .map(|_| ())
                .map_err(|_| TweenOutcome::BindingInvalidated)
        } else {
            let written = match (self.stored_is_color, value_ops::validated(value)) {
                (true, Some(Value::Vec4(v))) => {
                    let srgb = acacia_ui_paint::linear_to_srgb(v.clamp(glam::Vec4::ZERO, glam::Vec4::ONE).to_array());
                    Value::Color(acacia_core::Color::new(srgb[0], srgb[1], srgb[2], srgb[3]))
                }
                (false, Some(Value::Color(c))) => Value::Vec4(glam::Vec4::new(c.r, c.g, c.b, c.a)),
                (_, Some(v)) if v.shape() == self.shape => v,
                _ => return Err(TweenOutcome::BindingInvalidated),
            };
            state
                .write_material_property_now(self.element, &self.parameter, written)
                .map(|_| ())
                .map_err(|_| TweenOutcome::BindingInvalidated)
        }
    }

    pub(super) fn prepare(&mut self, world: &mut World) -> Result<(), TweenError> {
        self.check(world).map_err(|_| TweenError::MissingBinding)?;
        self.reservation = Some(
            world
                .get_resource_mut::<UiDocumentStore>()
                .ok_or(TweenError::MissingBinding)?
                .get_mut(self.entity)
                .ok_or(TweenError::MissingBinding)?
                .reserve_material_property(self.element, &self.parameter)
                .map_err(|_| TweenError::MissingBinding)?,
        );
        Ok(())
    }

    fn snapshot(&self, world: &World) -> Option<UiMaterialSnapshot> {
        world
            .get_resource::<UiDocumentStore>()?
            .get(self.entity)?
            .capture_material_property(self.element, &self.parameter)
            .ok()
    }

    pub(super) fn restore_physical_field(&mut self, world: &World) {
        self.restoration = self.snapshot(world).map(Box::new);
    }

    pub(super) fn capture_restoration(&mut self, world: &World) {
        if let Some(snapshot) = self.snapshot(world)
            && let Some(saved) = &mut self.restoration
        {
            **saved = snapshot;
        }
    }

    pub(super) fn resource_range(&self) -> (u8, u128, u64, u64) {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in self.parameter.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        (
            2,
            (u128::from(self.element.generation) << 64) | u128::from(self.element.slot),
            hash & !0xf,
            16,
        )
    }
}
