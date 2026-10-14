use crate::{TweenError, TweenOutcome, TweenValue, TweenValueKind};
use acacia_ecs::World;
use acacia_material::{
    AlphaMode, LitMaterial, Material, MaterialIdentity, MaterialStore, PbrMaterial,
    StylizedMaterial, UnlitMaterial,
};
use acacia_render3d::MaterialId;

#[derive(Debug)]
pub(super) struct BuiltinTarget {
    identity: MaterialIdentity,
    field: Field,
    update_lobes: bool,
}

#[derive(Debug)]
struct Field {
    read: fn(&dyn Material) -> Option<TweenValue>,
    write: fn(&mut dyn Material, TweenValue) -> Option<()>,
    offset: u64,
    bytes: u64,
    kind: TweenValueKind,
    rgb: bool,
}

trait FieldValue: Sized {
    const KIND: TweenValueKind;
    const RGB: bool = false;
    fn read(self) -> TweenValue;
    fn decode(value: TweenValue) -> Option<Self>;
}
impl FieldValue for f32 {
    const KIND: TweenValueKind = TweenValueKind::Scalar;
    fn read(self) -> TweenValue {
        TweenValue::F32(self)
    }
    fn decode(value: TweenValue) -> Option<Self> {
        if let TweenValue::F32(v) = value {
            Some(v)
        } else {
            None
        }
    }
}
impl FieldValue for [f32; 4] {
    const KIND: TweenValueKind = TweenValueKind::Vector4;
    fn read(self) -> TweenValue {
        TweenValue::Vec4(self.into())
    }
    fn decode(value: TweenValue) -> Option<Self> {
        if let TweenValue::Vec4(v) = value {
            Some(v.to_array())
        } else {
            None
        }
    }
}
impl FieldValue for [f32; 3] {
    const KIND: TweenValueKind = TweenValueKind::Vector4;
    const RGB: bool = true;
    fn read(self) -> TweenValue {
        TweenValue::Vec4(glam::Vec3::from(self).extend(1.))
    }
    fn decode(value: TweenValue) -> Option<Self> {
        if let TweenValue::Vec4(v) = value {
            (v.w == 1.).then(|| v.truncate().to_array())
        } else {
            None
        }
    }
}
impl FieldValue for AlphaMode {
    const KIND: TweenValueKind = TweenValueKind::Scalar;
    fn read(self) -> TweenValue {
        TweenValue::F32(match self {
            Self::Cutoff(v) => v,
            _ => f32::NAN,
        })
    }
    fn decode(value: TweenValue) -> Option<Self> {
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
            kind: <$value>::KIND,
            rgb: <$value>::RGB,
        }
    };
}
macro_rules! fields {
    ($material:ty, $name:expr; floats [$($float:ident),*]; rgba [$($color:ident),*]; rgb [$($rgb:ident),*]) => {
        match $name {
            $(stringify!($float) => field!($material, $float, f32),)*
            $(stringify!($color) => field!($material, $color, [f32; 4]),)*
            $(stringify!($rgb) => field!($material, $rgb, [f32; 3]),)*
            "alpha_cutoff" => field!($material, alpha_mode, AlphaMode),
            _ => return Err(TweenError::MissingBinding),
        }
    };
}

impl BuiltinTarget {
    pub(super) fn resolve(
        world: &World,
        id: MaterialId,
        name: &str,
        kind: TweenValueKind,
    ) -> Result<Self, TweenError> {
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
        if field.kind != kind {
            return Err(TweenError::TypeMismatch);
        }
        if (field.read)(material)
            .and_then(TweenValue::validated)
            .is_none()
        {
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
    pub(super) fn accepts(&self, value: TweenValue) -> bool {
        value.kind() == self.field.kind
            && value.validated().is_some()
            && (!self.field.rgb || matches!(value, TweenValue::Vec4(v) if v.w == 1.))
    }
    pub(super) fn range(&self) -> (u64, u64) {
        (self.field.offset, self.field.bytes)
    }
    pub(super) fn read(&self, world: &World, id: MaterialId) -> Result<TweenValue, TweenOutcome> {
        let store = world
            .get_resource::<MaterialStore>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.validate(&store, id)?;
        (self.field.read)(store.material(id).ok_or(TweenOutcome::TargetDestroyed)?)
            .and_then(TweenValue::validated)
            .ok_or(TweenOutcome::BindingInvalidated)
    }
    pub(super) fn write(
        &self,
        world: &mut World,
        id: MaterialId,
        value: TweenValue,
    ) -> Result<(), TweenOutcome> {
        let store = world
            .get_resource_mut::<MaterialStore>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.validate(store, id)?;
        let material = store
            .material_mut(id)
            .ok_or(TweenOutcome::TargetDestroyed)?;
        // Alpha-mode changes invalidate an alpha-cutoff binding instead of
        // silently switching an opaque or blended material to cutoff mode.
        (self.field.read)(material)
            .and_then(TweenValue::validated)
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
        MATERIAL_FLAG_ANISOTROPY, MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SHEEN,
        MATERIAL_FLAG_SPECULAR, MATERIAL_FLAG_TRANSMISSION, MATERIAL_LOBE_FLAGS,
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
            m.ior != 1.5
                || m.specular != 1.
                || m.specular_color != [1.; 3]
                || m.specular_texture.is_some(),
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
    .fold(0, |flags, (enabled, bit)| {
        flags | if enabled { bit } else { 0 }
    });
    m.lobe_flags = (m.lobe_flags & !MATERIAL_LOBE_FLAGS) | flags;
}
