mod authored;
mod builtin;

use crate::{TweenError, TweenOutcome, TweenTarget};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_material::{AuthoredMaterialStore, MaterialStore};
use acacia_render3d::MaterialId;
use acacia_value::{Value, ValueShape};

fn binding(id: MaterialId, parameter: &str) -> Result<super::AdapterTarget, TweenError> {
    if id.0.value().is_nil() || parameter.trim().is_empty() {
        return Err(TweenError::MissingBinding);
    }
    let bits = id.0.value().as_u128();
    Ok(super::AdapterTarget::Material {
        id_lo: bits as u64,
        id_hi: (bits >> 64) as u64,
        parameter: parameter.to_owned(),
    })
}

impl TweenTarget<f32> {
    /// Material parameter names match native fields or authored shader properties.
    pub fn material_float(id: MaterialId, parameter: &str) -> Result<Self, TweenError> {
        Ok(Self::adapter(binding(id, parameter)?))
    }
}

impl<T: crate::TweenType> TweenTarget<T> {
    /// RGB properties require alpha one; RGBA properties animate all four channels.
    /// `Color` or `Vec4`, which leaves HDR values unrestricted.
    pub fn material_color(id: MaterialId, parameter: &str) -> Result<Self, TweenError> {
        crate::tween::require_rgba::<T>()?;
        Ok(Self::adapter(binding(id, parameter)?))
    }
}

#[derive(Debug)]
pub(crate) struct MaterialTarget {
    id: MaterialId,
    access: Access,
}

#[derive(Debug)]
enum Access {
    Builtin(builtin::BuiltinTarget),
    Authored(authored::AuthoredTarget),
}

impl MaterialTarget {
    pub(super) fn resolve(
        world: &World,
        lo: u64,
        hi: u64,
        parameter: &str,
        shape: ValueShape,
    ) -> Result<Self, TweenError> {
        let id = MaterialId(AssetId::from_uuid(uuid::Uuid::from_u128(
            (u128::from(hi) << 64) | u128::from(lo),
        )));
        binding(id, parameter)?;
        let builtin = world.get_resource::<MaterialStore>().is_some_and(|s| s.contains(id));
        let authored = world
            .get_resource::<AuthoredMaterialStore>()
            .is_some_and(|s| s.contains(id));
        let access = match (builtin, authored) {
            (true, false) => Access::Builtin(builtin::BuiltinTarget::resolve(world, id, parameter, shape)?),
            (false, true) => Access::Authored(authored::AuthoredTarget::resolve(world, id, parameter, shape)?),
            (true, true) => return Err(TweenError::InvalidComposition),
            _ => return Err(TweenError::MissingBinding),
        };
        Ok(Self { id, access })
    }

    pub(super) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        match &self.access {
            Access::Builtin(t) => t.read(world, self.id),
            Access::Authored(t) => t.read(world, self.id),
        }
    }

    pub(super) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        if !self.accepts(value.clone()) {
            return Err(TweenOutcome::BindingInvalidated);
        }
        match &self.access {
            Access::Builtin(t) => t.write(world, self.id, value),
            Access::Authored(t) => t.write(world, self.id, value),
        }
    }

    pub(super) fn accepts(&self, value: Value) -> bool {
        match &self.access {
            Access::Builtin(t) => t.accepts(value),
            Access::Authored(t) => t.accepts(value),
        }
    }

    pub(super) fn resource_range(&self) -> (u8, u128, u64, u64) {
        let (offset, bytes) = match &self.access {
            Access::Builtin(t) => t.range(),
            Access::Authored(t) => t.range(),
        };
        (0, self.id.0.value().as_u128(), offset, bytes)
    }

    pub(super) fn prepare(&mut self, world: &mut World) -> Result<(), TweenError> {
        if let Access::Authored(t) = &mut self.access {
            t.prepare(world, self.id)?;
        }
        Ok(())
    }

    pub(super) fn restore_physical_field(&mut self, world: &World) {
        if let Access::Authored(t) = &mut self.access {
            t.restore_physical_field(world, self.id);
        }
    }

    pub(super) fn capture_restoration(&mut self, world: &World) {
        if let Access::Authored(t) = &mut self.access {
            t.capture_restoration(world, self.id);
        }
    }
}
