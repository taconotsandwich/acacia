use std::collections::HashMap;

use acacia_ecs::Resource;
use acacia_ecs::system::param::{Res, ResMut};
use acacia_render::material::MaterialBindingLayout;
use acacia_render3d::MaterialId;
use acacia_render3d::engine::{MaterialBindingLayouts, material_property_key_bits};

use crate::engine::builtin_fields;
use crate::material::{MaterialIdentity, MaterialStore};
use crate::project_material::{AuthoredMaterialIdentity, AuthoredMaterialStore};

/// The identity each material was last published under.
#[derive(Default)]
pub(crate) struct PublishedMaterials {
    builtin: HashMap<MaterialId, MaterialIdentity>,
    authored: HashMap<MaterialId, AuthoredMaterialIdentity>,
}

impl Resource for PublishedMaterials {}

/// Publish the binding layout and own uniform values of every material the
/// stores hold to [`MaterialBindingLayouts`], which material overrides are
/// checked against, and drop the materials no store holds any more. It does
/// nothing while no store changes.
pub(crate) fn publish_material_layouts(
    layouts: Option<ResMut<'_, MaterialBindingLayouts>>,
    published: Option<ResMut<'_, PublishedMaterials>>,
    materials: Option<Res<'_, MaterialStore>>,
    authored: Option<Res<'_, AuthoredMaterialStore>>,
) {
    let (Some(mut layouts), Some(mut published)) = (layouts, published) else {
        return;
    };
    let unchanged = materials.as_ref().is_some_and(|store| !store.is_changed())
        && authored.as_ref().is_some_and(|store| !store.is_changed())
        && !layouts.is_changed()
        && !published.is_changed();
    if unchanged {
        return;
    }
    let mut changed = false;
    if let Some(materials) = &materials {
        for (id, material) in materials.iter() {
            let Some(identity) = materials.identity(id) else {
                continue;
            };
            if published.builtin.get(&id) == Some(&identity) {
                continue;
            }
            let kind = material.pipeline_kind();
            layouts.publish_builtin(id, kind, |key, _| {
                builtin_fields::field(kind, key)
                    .and_then(|field| field.read(material))
                    .unwrap_or_default()
            });
            published.builtin.insert(id, identity);
            changed = true;
        }
    }
    if let Some(authored) = &authored {
        for (id, asset) in authored.iter() {
            let identity = asset.identity();
            if published.authored.get(&id) == Some(&identity) {
                continue;
            }
            let words = acacia_render::engine::material_instance_uniform_words(&asset.instance);
            layouts.publish(id, MaterialBindingLayout::from_shader(&asset.shader), |key, _| {
                let mut value = [0; 4];
                if let Some(range) = asset.uniform_range(material_property_key_bits(key))
                    && let Some(own) = words.get(range)
                {
                    value[..own.len()].copy_from_slice(own);
                }
                value
            });
            published.authored.insert(id, identity);
            changed = true;
        }
    }
    let count = published.builtin.len() + published.authored.len();
    published
        .builtin
        .retain(|id, _| materials.as_ref().is_some_and(|store| store.contains(*id)));
    published
        .authored
        .retain(|id, _| authored.as_ref().is_some_and(|store| store.contains(*id)));
    if changed || published.builtin.len() + published.authored.len() != count {
        layouts.retain(|id| published.builtin.contains_key(&id) || published.authored.contains_key(&id));
    }
}

#[cfg(test)]
#[path = "../tests/systems/material_layouts.rs"]
mod tests;
