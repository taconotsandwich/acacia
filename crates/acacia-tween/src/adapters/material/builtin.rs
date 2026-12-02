use crate::{TweenError, TweenOutcome, value_ops};
use acacia_ecs::World;
use acacia_material::{
    AlphaMode, LitMaterial, Material, MaterialIdentity, MaterialStore, PbrMaterial, StylizedMaterial, UnlitMaterial,
};
use acacia_render3d::MaterialId;
use acacia_value::{Value, ValueShape};

#[derive(Debug)]
pub(super) struct BuiltinTarget {
    identity: MaterialIdentity,
    field: Field,
    update_lobes: bool,
}

#[derive(Debug)]
struct Field {
    read: fn(&dyn Material) -> Option<Value>,
    write: fn(&mut dyn Material, Value) -> Option<()>,
    offset: u64,
    bytes: u64,
    shape: ValueShape,
    rgb: bool,
}

trait FieldValue: Sized {
    const SHAPE: ValueShape;
    const RGB: bool = false;
    fn read(self) -> Value;
    fn decode(value: Value) -> Option<Self>;
}
impl FieldValue for f32 {
    const SHAPE: ValueShape = ValueShape::Float;
    fn read(self) -> Value {
        Value::from_f32(self)
    }
    fn decode(value: Value) -> Option<Self> {
        value.as_finite_f32()
    }
}
impl FieldValue for acacia_core::Color {
    const SHAPE: ValueShape = ValueShape::Vec4;
    fn read(self) -> Value {
        Value::Vec4(glam::Vec4::new(self.r, self.g, self.b, self.a))
    }
    fn decode(value: Value) -> Option<Self> {
        if let Value::Vec4(v) = value {
            Some(Self::new(v.x, v.y, v.z, v.w))
        } else {
            None
        }
    }
}
impl FieldValue for [f32; 3] {
    const SHAPE: ValueShape = ValueShape::Vec4;
    const RGB: bool = true;
    fn read(self) -> Value {
        Value::Vec4(glam::Vec3::from(self).extend(1.))
    }
    fn decode(value: Value) -> Option<Self> {
        if let Value::Vec4(v) = value {
            (v.w == 1.).then(|| v.truncate().to_array())
        } else {
            None
        }
    }
}
impl FieldValue for AlphaMode {
    const SHAPE: ValueShape = ValueShape::Float;
    fn read(self) -> Value {
        Value::Float(match self {
            Self::Cutoff(v) => f64::from(v),
            _ => f64::NAN,
        })
    }
    fn decode(value: Value) -> Option<Self> {
        f32::decode(value).map(Self::Cutoff)
    }
}

macro_rules! field {
    ($material:ty, $field:ident, $value:ty) => {
        Field {
            read: |m| Some(m.as_any().downcast_ref::<$material>()?.$field.read()),
            write: |m, v| {
                m.as_any_mut().downcast_mut::<$material>()?.$field = <$value>::decode(v)?;
                Some(())
            },
            offset: std::mem::offset_of!($material, $field) as u64,
            bytes: std::mem::size_of::<$value>() as u64,
            shape: <$value>::SHAPE,
            rgb: <$value>::RGB,
        }
    };
}
macro_rules! fields {
    ($material:ty, $name:expr; floats [$($float:ident),*]; rgba [$($color:ident),*]; rgb [$($rgb:ident),*]) => {
        match $name {
            $(stringify!($float) => field!($material, $float, f32),)*
            $(stringify!($color) => field!($material, $color, acacia_core::Color),)*
            $(stringify!($rgb) => field!($material, $rgb, [f32; 3]),)*
            "alpha_cutoff" => field!($material, alpha_mode, AlphaMode),
            _ => return Err(TweenError::MissingBinding),
        }
    };
}

impl BuiltinTarget {
    pub(super) fn resolve(world: &World, id: MaterialId, name: &str, shape: ValueShape) -> Result<Self, TweenError> {
        let store = world
            .get_resource::<MaterialStore>()
            .ok_or(TweenError::MissingBinding)?;
        let material = store.material(id).ok_or(TweenError::MissingBinding)?;
        let field = if material.as_any().is::<UnlitMaterial>() {
            fields!(UnlitMaterial, name; floats [uv_rotation]; rgba [base_color]; rgb [])
        } else if material.as_any().is::<LitMaterial>() {
            fields!(LitMaterial, name; floats [shininess]; rgba [base_color]; rgb [])
        } else if material.as_any().is::<PbrMaterial>() {
            fields!(PbrMaterial, name;
                floats [metallic, roughness, normal_scale, occlusion_strength, emissive_strength, uv_rotation,
                    clearcoat, clearcoat_roughness, sheen_roughness, ior, specular, transmission, thickness,
                    attenuation_distance, anisotropy_strength, anisotropy_rotation];
                rgba [base_color]; rgb [emissive_color, sheen_color, specular_color, attenuation_color])
        } else if material.as_any().is::<StylizedMaterial>() {
            fields!(StylizedMaterial, name;
                floats [shadow_strength, shadow_threshold, shadow_softness, matcap_strength, rim_strength, rim_width, outline_width];
                rgba [base_color, shade_color, rim_color, outline_color]; rgb [])
        } else {
            return Err(TweenError::MissingBinding);
        };
        if field.shape != shape {
            return Err(TweenError::TypeMismatch);
        }
        if (field.read)(material).and_then(value_ops::validated).is_none() {
            return Err(TweenError::MissingBinding);
        }
        Ok(Self {
            identity: store.identity(id).ok_or(TweenError::MissingBinding)?,
            field,
            update_lobes: material.as_any().is::<PbrMaterial>()
                && matches!(
                    name,
                    "clearcoat"
                        | "sheen_color"
                        | "ior"
                        | "specular"
                        | "specular_color"
                        | "transmission"
                        | "anisotropy_strength"
                ),
        })
    }

    fn validate(&self, store: &MaterialStore, id: MaterialId) -> Result<(), TweenOutcome> {
        if store.identity(id).as_ref() == Some(&self.identity) {
            Ok(())
        } else {
            Err(TweenOutcome::TargetDestroyed)
        }
    }
    pub(super) fn accepts(&self, value: Value) -> bool {
        value.shape() == self.field.shape
            && (!self.field.rgb || matches!(value, Value::Vec4(v) if v.w == 1.))
            && value_ops::validated(value).is_some()
    }
    pub(super) fn range(&self) -> (u64, u64) {
        (self.field.offset, self.field.bytes)
    }
    pub(super) fn read(&self, world: &World, id: MaterialId) -> Result<Value, TweenOutcome> {
        let store = world
            .get_resource::<MaterialStore>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.validate(&store, id)?;
        (self.field.read)(store.material(id).ok_or(TweenOutcome::TargetDestroyed)?)
            .and_then(value_ops::validated)
            .ok_or(TweenOutcome::BindingInvalidated)
    }
    pub(super) fn write(&self, world: &mut World, id: MaterialId, value: Value) -> Result<(), TweenOutcome> {
        let store = world
            .get_resource_mut::<MaterialStore>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.validate(store, id)?;
        let material = store.material_mut(id).ok_or(TweenOutcome::TargetDestroyed)?;
        // Alpha-mode changes invalidate an alpha-cutoff binding instead of
        // silently switching an opaque or blended material to cutoff mode.
        (self.field.read)(material)
            .and_then(value_ops::validated)
            .ok_or(TweenOutcome::BindingInvalidated)?;
        (self.field.write)(material, value).ok_or(TweenOutcome::BindingInvalidated)?;
        if self.update_lobes {
            update_lobes(
                material
                    .as_any_mut()
                    .downcast_mut::<PbrMaterial>()
                    .ok_or(TweenOutcome::BindingInvalidated)?,
            );
        }
        Ok(())
    }
}

fn update_lobes(m: &mut PbrMaterial) {
    use acacia_material::material::{
        MATERIAL_FLAG_ANISOTROPY, MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SHEEN, MATERIAL_FLAG_SPECULAR,
        MATERIAL_FLAG_TRANSMISSION, MATERIAL_LOBE_FLAGS,
    };
    let flags = [
        (
            m.clearcoat > 0. || m.clearcoat_texture.is_some(),
            MATERIAL_FLAG_CLEARCOAT,
        ),
        (
            m.sheen_color.iter().any(|v| *v > 0.) || m.sheen_color_texture.is_some(),
            MATERIAL_FLAG_SHEEN,
        ),
        (
            m.ior != 1.5 || m.specular != 1. || m.specular_color != [1.; 3] || m.specular_texture.is_some(),
            MATERIAL_FLAG_SPECULAR,
        ),
        (
            m.transmission > 0. || m.transmission_texture.is_some(),
            MATERIAL_FLAG_TRANSMISSION,
        ),
        (
            m.anisotropy_strength != 0. || m.anisotropy_texture.is_some(),
            MATERIAL_FLAG_ANISOTROPY,
        ),
    ]
    .into_iter()
    .fold(0, |flags, (enabled, bit)| flags | if enabled { bit } else { 0 });
    m.lobe_flags = (m.lobe_flags & !MATERIAL_LOBE_FLAGS) | flags;
}
