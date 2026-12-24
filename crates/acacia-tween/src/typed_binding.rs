use std::{marker::PhantomData, sync::Arc};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;

use acacia_value::{Value, ValueShape};

use crate::{TweenError, TweenRegistry, TweenType, value_ops};

type Reader = dyn Fn(&World, Entity) -> Option<Value> + Send + Sync;
type Writer = dyn Fn(&mut World, Entity, Value) -> Option<()> + Send + Sync;

pub struct RegisteredField {
    pub component: ComponentTypeId,
    pub byte_offset: u32,
    pub shape: ValueShape,
    read: Box<Reader>,
    write: Box<Writer>,
}

impl core::fmt::Debug for RegisteredField {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RegisteredField")
            .field("component", &self.component)
            .field("byte_offset", &self.byte_offset)
            .field("shape", &self.shape)
            .finish_non_exhaustive()
    }
}

impl RegisteredField {
    pub fn read(&self, world: &World, entity: Entity) -> Option<Value> {
        (self.read)(world, entity)
    }
    pub fn write(&self, world: &mut World, entity: Entity, value: Value) -> Option<()> {
        (self.write)(world, entity, value)
    }
}

/// A validated field name and value type. Access is resolved for each playback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TweenBinding<T: TweenType> {
    component: ComponentTypeId,
    field_path: Arc<str>,
    byte_offset: u32,
    marker: PhantomData<T>,
}

impl<T: TweenType> TweenBinding<T> {
    pub(crate) fn resolve(world: &World, component: ComponentTypeId, field_path: &str) -> Result<Self, TweenError> {
        let field = resolve(world, component, field_path, T::SHAPE)?;
        Ok(Self {
            component,
            field_path: field_path.into(),
            byte_offset: field.byte_offset,
            marker: PhantomData,
        })
    }

    pub(crate) fn component_type(&self) -> ComponentTypeId {
        self.component
    }
    pub fn field_path(&self) -> &str {
        &self.field_path
    }
    pub fn byte_offset(&self) -> u32 {
        self.byte_offset
    }

    /// Register metadata for a byte-accessible component. Offsets are checked
    /// against the registered layout; registration never exposes a pointer.
    pub(crate) fn register(
        world: &mut World,
        component: ComponentTypeId,
        field_path: &str,
        byte_offset: u32,
    ) -> Result<Self, TweenError> {
        register_bytes(world, component, field_path, byte_offset, T::SHAPE)?;
        Self::resolve(world, component, field_path)
    }

    /// Register safe typed accessors for a native Rust component. The offset
    /// identifies overlapping ownership; reads and writes use the accessors.
    pub(crate) fn register_native<C: Send + Sync + 'static>(
        world: &mut World,
        field_path: &str,
        byte_offset: u32,
        get: fn(&C) -> T,
        set: fn(&mut C, T),
    ) -> Result<Self, TweenError> {
        let component = ComponentTypeId::of::<C>();
        validate_layout(world, component, field_path, byte_offset, T::SHAPE, false)?;
        let field = RegisteredField {
            component,
            byte_offset,
            shape: T::SHAPE,
            read: Box::new(move |world, entity| Some(get(&*world.get_component::<C>(entity)?).into_value())),
            write: Box::new(move |world, entity, value| {
                let value = T::from_value(value)?;
                let mut component = world.get_component_mut::<C>(entity)?;
                set(&mut component, value);
                Some(())
            }),
        };
        insert(world, field_path, field)?;
        Self::resolve(world, component, field_path)
    }
}

pub(crate) fn resolve_offset(
    world: &World,
    component: ComponentTypeId,
    offset: u32,
    shape: ValueShape,
) -> Result<Arc<RegisteredField>, TweenError> {
    let registry = world
        .get_resource::<TweenRegistry>()
        .ok_or(TweenError::MissingBinding)?;
    let mut wrong_type = false;
    for field in registry.fields.values() {
        if field.component == component && field.byte_offset == offset {
            if field.shape == shape {
                return Ok(field.clone());
            }
            wrong_type = true;
        }
    }
    Err(if wrong_type {
        TweenError::TypeMismatch
    } else {
        TweenError::MissingBinding
    })
}

pub fn resolve(
    world: &World,
    component: ComponentTypeId,
    path: &str,
    shape: ValueShape,
) -> Result<Arc<RegisteredField>, TweenError> {
    let field = world
        .get_resource::<TweenRegistry>()
        .and_then(|r| r.fields.get(&(component, Arc::from(path))).cloned())
        .ok_or(TweenError::MissingBinding)?;
    if field.shape != shape {
        return Err(TweenError::TypeMismatch);
    }
    Ok(field)
}

fn validate_layout(
    world: &World,
    component: ComponentTypeId,
    path: &str,
    offset: u32,
    shape: ValueShape,
    bytes: bool,
) -> Result<(), TweenError> {
    if path.trim().is_empty() || path.len() > 4096 || path.split('.').any(|part| part.trim().is_empty()) {
        return Err(TweenError::MissingBinding);
    }
    let info = world
        .component_registry()
        .get(component)
        .ok_or(TweenError::MissingBinding)?;
    if info.byte_accessible != bytes
        || !offset.is_multiple_of(4)
        || (offset as usize)
            .checked_add(value_ops::byte_count(shape))
            .is_none_or(|end| end > info.layout.size())
    {
        return Err(TweenError::MissingBinding);
    }
    Ok(())
}

fn insert(world: &mut World, path: &str, field: RegisteredField) -> Result<(), TweenError> {
    if world.get_resource::<TweenRegistry>().is_none() {
        world.insert_resource(TweenRegistry::default());
    }
    let mut registry = world.get_resource_mut::<TweenRegistry>().expect("inserted registry");
    let key = (field.component, Arc::from(path));
    if let Some(previous) = registry.fields.get(&key) {
        return if previous.shape == field.shape && previous.byte_offset == field.byte_offset {
            Ok(())
        } else {
            Err(TweenError::TypeMismatch)
        };
    }
    registry.fields.insert(key, Arc::new(field));
    Ok(())
}

pub fn register_bytes(
    world: &mut World,
    component: ComponentTypeId,
    path: &str,
    byte_offset: u32,
    shape: ValueShape,
) -> Result<(), TweenError> {
    validate_layout(world, component, path, byte_offset, shape, true)?;
    let start = byte_offset as usize;
    let end = start + value_ops::byte_count(shape);
    insert(
        world,
        path,
        RegisteredField {
            component,
            byte_offset,
            shape,
            read: Box::new(move |world, entity| {
                let bytes = world.get_component_bytes_by_id(entity, component)?;
                let mut parts = [0.0; 4];
                for (part, bytes) in parts.iter_mut().zip(bytes.get(start..end)?.as_chunks::<4>().0) {
                    *part = f32::from_ne_bytes(*bytes);
                }
                value_ops::from_components(shape, parts)
            }),
            write: Box::new(move |world, entity, value| {
                if value.shape() != shape {
                    return None;
                }
                let bytes = world.get_component_bytes_mut_by_id(entity, component)?;
                for (bytes, part) in bytes
                    .get_mut(start..end)?
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(value_ops::components(&value))
                {
                    bytes.copy_from_slice(&part.to_ne_bytes());
                }
                Some(())
            }),
        },
    )
}
