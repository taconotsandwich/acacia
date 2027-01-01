//! A world whose binding layouts hold one built-in PBR material and one
//! project material, with mesh renderers that name them: what the material
//! tween tests of this crate and of `acacia-tween` drive. It names no
//! material store, so `acacia-tween` can include it without depending on
//! `acacia-material`.

use acacia_core::{AssetId, Entity, MaterialPipelineKind};
use acacia_ecs::World;
use acacia_render::material::{MaterialBindingLayout, MaterialPropertyKind, PROJECT_MATERIAL_BINDING_DOMAIN};
use acacia_render3d::engine::{MaterialBindingLayouts, install_material_overrides};
use acacia_render3d::{BillboardRenderer, Decal, MaterialId, MaterialPropertyKey, MeshRenderer, pbr_material_keys};

/// The rows of the project material, in layout order; a fixture names a
/// property by its index here.
pub const PROJECT_PROPERTIES: [(&str, MaterialPropertyKind); 4] = [
    ("roughness", MaterialPropertyKind::Float),
    ("tint", MaterialPropertyKind::Color),
    ("other", MaterialPropertyKind::Float),
    ("glow", MaterialPropertyKind::Vec3),
];

/// The built-in PBR material.
pub fn builtin() -> MaterialId {
    MaterialId(AssetId::from_stable_name("test://tween-builtin-material"))
}

/// The project material.
pub fn project() -> MaterialId {
    MaterialId(AssetId::from_stable_name("test://tween-material"))
}

/// The binding layout of the project material.
pub fn project_layout() -> MaterialBindingLayout {
    MaterialBindingLayout::from_rows(PROJECT_MATERIAL_BINDING_DOMAIN, &PROJECT_PROPERTIES)
}

/// `values` packed as uniform words, the unused words zero.
pub fn words(values: &[f32]) -> [u32; 4] {
    let mut words = [0; 4];
    for (word, value) in words.iter_mut().zip(values) {
        *word = value.to_bits();
    }
    words
}

/// The project material's own values: roughness 0.25, a white tint, other
/// 0.75 and a black glow.
fn project_value(key: MaterialPropertyKey) -> [u32; 4] {
    if key == MaterialPropertyKey::new("roughness") {
        words(&[0.25])
    } else if key == MaterialPropertyKey::new("tint") {
        words(&[1.0; 4])
    } else if key == MaterialPropertyKey::new("other") {
        words(&[0.75])
    } else {
        words(&[])
    }
}

/// The built-in material's own values: a white base color, roughness 0.5
/// and zero for every other row.
fn builtin_value(key: MaterialPropertyKey) -> [u32; 4] {
    if key == pbr_material_keys::BASE_COLOR {
        words(&[1.0; 4])
    } else if key == pbr_material_keys::ROUGHNESS {
        words(&[0.5])
    } else {
        words(&[])
    }
}

/// Register the renderers with their override sets and publish both
/// materials.
pub fn install(world: &mut World) {
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<Decal>("Decal");
    install_material_overrides(world);
    let mut layouts = world.resource_mut::<MaterialBindingLayouts>();
    layouts.publish_builtin(builtin(), MaterialPipelineKind::Pbr, |key, _| builtin_value(key));
    layouts.publish(project(), project_layout(), |key, _| project_value(key));
}

/// A mesh renderer that draws `material`.
pub fn spawn(world: &mut World, material: MaterialId) -> Entity {
    let entity = world.spawn();
    world.insert(entity, MeshRenderer::default().with_material(material.into()));
    entity
}
