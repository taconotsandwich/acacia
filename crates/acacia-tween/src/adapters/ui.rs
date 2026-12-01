use crate::{TweenError, TweenOutcome, TweenTarget, TweenType, value_ops};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::motion::{
    UiPropertyBackend, UiPropertyError, UiPropertyPort, UiPropertySnapshot, UiPropertyValueShape, UiReservationToken,
};
use acacia_ui_api::{UiElementId, UiPropertyId};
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

impl TweenTarget<f32> {
    /// Numeric UI longhand. Lengths use logical pixels; angles use radians.
    /// Scalar scale captures X and writes both axes. Each UI longhand is one
    /// track, so `scale` cannot overlap `UiTarget::ui_vector2` for `scale`.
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

fn map_error(error: UiPropertyError) -> TweenOutcome {
    match error {
        UiPropertyError::TargetDestroyed => TweenOutcome::TargetDestroyed,
        UiPropertyError::BindingInvalidated | UiPropertyError::UnsupportedProperty => TweenOutcome::BindingInvalidated,
    }
}

fn restoration_token(shape: UiPropertyValueShape) -> Value {
    match shape {
        UiPropertyValueShape::Number | UiPropertyValueShape::Pixels | UiPropertyValueShape::Radians => Value::Float(0.),
        UiPropertyValueShape::Position | UiPropertyValueShape::Scale => Value::Vec2(glam::Vec2::ZERO),
        UiPropertyValueShape::Color { .. } => Value::Vec4(glam::Vec4::ZERO),
    }
}

fn port_backend(world: &World) -> Result<&'static dyn UiPropertyBackend, TweenOutcome> {
    world
        .get_resource::<UiPropertyPort>()
        .map(|port| port.backend())
        .ok_or(TweenOutcome::BindingInvalidated)
}

pub(crate) struct UiTarget {
    pub(super) entity: Entity,
    element: UiElementId,
    property: UiPropertyId,
    shape: UiPropertyValueShape,
    backend: &'static dyn UiPropertyBackend,
    reservation: Option<Box<dyn UiReservationToken>>,
    restoration: Option<Box<dyn UiPropertySnapshot>>,
}

impl std::fmt::Debug for UiTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiTarget")
            .field("entity", &self.entity)
            .field("element", &self.element)
            .field("property", &self.property)
            .field("shape", &self.shape)
            .finish_non_exhaustive()
    }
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
        let port = world
            .get_resource::<UiPropertyPort>()
            .ok_or(TweenError::MissingBinding)?;
        let backend = port.backend();
        let property = UiPropertyId::new(property);
        let shape = backend.resolve_shape(property, shape).map_err(|error| match error {
            UiPropertyError::UnsupportedProperty => TweenError::TypeMismatch,
            _ => TweenError::MissingBinding,
        })?;
        let target = Self {
            entity: Entity::new(entity as u32, (entity >> 32) as u32),
            element: UiElementId::new(slot, generation),
            property,
            shape,
            backend,
            reservation: None,
            restoration: None,
        };
        target.check(world).map_err(|_| TweenError::MissingBinding)?;
        Ok(target)
    }

    pub(super) fn check(&self, world: &World) -> Result<(), TweenOutcome> {
        let backend = port_backend(world)?;
        backend
            .validate(
                world,
                self.entity,
                self.element,
                self.property,
                self.reservation.as_deref(),
            )
            .map_err(map_error)
    }

    pub(super) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        let backend = port_backend(world)?;
        let value = backend
            .read_value(world, self.entity, self.element, self.property, self.shape)
            .map_err(map_error)?;
        // Restoration uses the full CSS snapshot, including keywords and units.
        // Its numeric token is never sampled or written into a computed style.
        value
            .or_else(|| self.restoration.as_ref().map(|_| restoration_token(self.shape)))
            .and_then(value_ops::validated)
            .ok_or(TweenOutcome::BindingInvalidated)
    }

    pub(super) fn accepts(&self, value: Value) -> bool {
        self.backend.accepts(self.property, self.shape, value)
    }

    pub(super) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        let backend = port_backend(world)?;
        if let Some(saved) = &self.restoration {
            backend
                .restore_snapshot(world, self.entity, self.element, saved.as_ref())
                .map_err(map_error)
        } else {
            backend
                .write_script_value(world, self.entity, self.element, self.property, self.shape, value)
                .map_err(map_error)
        }
    }

    pub(super) fn prepare(&mut self, world: &mut World) -> Result<(), TweenError> {
        self.check(world).map_err(|_| TweenError::MissingBinding)?;
        let reservation = self
            .backend
            .reserve(world, self.entity, self.element, self.property)
            .map_err(|_| TweenError::MissingBinding)?;
        self.reservation = Some(reservation);
        Ok(())
    }

    pub(super) fn restore_physical_field(&mut self, world: &World) {
        if let Ok(backend) = port_backend(world) {
            self.restoration = backend.capture_snapshot(world, self.entity, self.element, self.property);
        }
    }

    pub(super) fn capture_restoration(&mut self, world: &World) {
        if let (Ok(backend), Some(saved)) = (port_backend(world), self.restoration.as_mut()) {
            backend.refresh_snapshot(world, self.entity, self.element, self.property, saved.as_mut());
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
    reservation: Option<Box<dyn UiReservationToken>>,
    restoration: Option<Box<dyn UiPropertySnapshot>>,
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
        let port = world
            .get_resource::<UiPropertyPort>()
            .ok_or(TweenError::MissingBinding)?;
        let entity = Entity::new(entity as u32, (entity >> 32) as u32);
        let element = UiElementId::new(slot, generation);
        let stored_is_color = port
            .backend()
            .material_resolve(world, entity, element, parameter, shape)
            .map_err(|error| match error {
                UiPropertyError::UnsupportedProperty => TweenError::TypeMismatch,
                _ => TweenError::MissingBinding,
            })?;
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

    pub(super) fn check(&self, world: &World) -> Result<(), TweenOutcome> {
        let backend = port_backend(world)?;
        backend
            .material_validate(
                world,
                self.entity,
                self.element,
                &self.parameter,
                self.reservation.as_deref(),
            )
            .map_err(map_error)
    }

    pub(super) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        let backend = port_backend(world)?;
        let value = backend
            .material_read(
                world,
                self.entity,
                self.element,
                &self.parameter,
                self.shape,
                self.restoration.is_some(),
            )
            .map_err(map_error)?;
        value_ops::validated(value).ok_or(TweenOutcome::BindingInvalidated)
    }

    pub(super) fn accepts(&self, value: Value) -> bool {
        value.shape() == self.shape
            && value_ops::validated(value.clone()).is_some()
            && !(self.shape == ValueShape::Vec4
                && self.stored_is_color
                && matches!(value, Value::Vec4(v) if v.min_element() < 0. || v.max_element() > 1.))
    }

    pub(super) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        let backend = port_backend(world)?;
        if let Some(saved) = &self.restoration {
            backend
                .material_restore_snapshot(world, self.entity, self.element, &self.parameter, saved.as_ref())
                .map_err(map_error)
        } else {
            backend
                .material_write(
                    world,
                    self.entity,
                    self.element,
                    &self.parameter,
                    self.shape,
                    self.stored_is_color,
                    value,
                )
                .map_err(map_error)
        }
    }

    pub(super) fn prepare(&mut self, world: &mut World) -> Result<(), TweenError> {
        let backend = port_backend(world).map_err(|_| TweenError::MissingBinding)?;
        let reservation = backend
            .material_reserve(world, self.entity, self.element, &self.parameter)
            .map_err(|_| TweenError::MissingBinding)?;
        self.reservation = Some(reservation);
        Ok(())
    }

    pub(super) fn restore_physical_field(&mut self, world: &World) {
        if let Ok(backend) = port_backend(world) {
            self.restoration = backend.material_capture_snapshot(world, self.entity, self.element, &self.parameter);
        }
    }

    pub(super) fn capture_restoration(&mut self, world: &World) {
        if let (Ok(backend), Some(saved)) = (port_backend(world), self.restoration.as_mut()) {
            backend.material_refresh_snapshot(world, self.entity, self.element, &self.parameter, saved.as_mut());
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
