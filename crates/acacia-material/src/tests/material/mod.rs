use std::any::Any;

use super::*;
use crate::engine::MaterialEngine;
use acacia_core::{AssetId, MaterialPipelineKind};

struct MatA {
    pub value: f32,
}
impl MaterialEngine for MatA {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Unlit
    }
}
impl Material for MatA {
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }
}

struct MatB;
impl MaterialEngine for MatB {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Lit
    }
}
impl Material for MatB {
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }
}

#[test]
fn insert_and_get() {
    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(id, MatA { value: 42.0 });
    let got = store.get::<MatA>(id).unwrap();
    assert_eq!(got.value, 42.0);
}

#[test]
fn an_edit_a_replacement_and_another_store_each_give_a_new_identity() {
    let id = MaterialId(AssetId::new());
    let mut store = MaterialStore::new();
    store.insert(id, MatA { value: 1. });
    let original = store.identity(id).unwrap();
    assert!(store.get::<MatA>(id).is_some());
    assert!(store.get_mut::<MatB>(id).is_none());
    assert_eq!(store.identity(id).unwrap(), original);
    store.get_mut::<MatA>(id).unwrap().value = 2.;
    let edited = store.identity(id).unwrap();
    assert_ne!(edited, original);
    store.insert(id, MatA { value: 3. });
    let replacement = store.identity(id).unwrap();
    assert_ne!(replacement, original);
    assert_ne!(replacement, edited);
    store.remove(id);
    assert!(store.identity(id).is_none());
    store.insert(id, MatA { value: 4. });
    assert_ne!(store.identity(id).unwrap(), replacement);
    let mut next_store = MaterialStore::new();
    next_store.insert(id, MatA { value: 5. });
    assert_ne!(store.identity(id), next_store.identity(id));
}

#[test]
fn get_wrong_type_returns_none() {
    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(id, MatA { value: 1.0 });
    assert!(store.get::<MatB>(id).is_none());
}

#[test]
fn contains_works() {
    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    assert!(!store.contains(id));
    store.insert(id, MatA { value: 0.0 });
    assert!(store.contains(id));
}

#[test]
fn remove_works() {
    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(id, MatA { value: 0.0 });
    assert!(store.remove(id));
    assert!(!store.contains(id));
    assert!(!store.remove(id));
}

#[test]
fn pass_info_is_available_without_downcasting() {
    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(id, MatA { value: 0.0 });

    let info = store.pass_info(id).unwrap();
    assert_eq!(info.pipeline, MaterialPipelineKind::Unlit);
    assert!(info.passes.contains(MaterialPassMask::FORWARD));
    assert!(info.passes.contains(MaterialPassMask::SHADOW));
}

#[test]
fn blend_material_passes_are_transparent_and_not_shadow_casters() {
    let info = MaterialPassInfo::for_builtin(MaterialPipelineKind::Lit, AlphaMode::Blend);
    assert!(info.passes.contains(MaterialPassMask::FORWARD));
    assert!(info.passes.contains(MaterialPassMask::TRANSPARENT));
    assert!(!info.passes.contains(MaterialPassMask::SHADOW));
}

#[test]
fn surface_lobes_route_like_builtin_pbr() {
    use acacia_render::material::{
        MaterialPbrLobes, MaterialShaderRender, MaterialSurfaceState, MaterialSystemUniforms,
    };

    let uniforms = MaterialSystemUniforms {
        alpha_cutoff_offset: 0,
        double_sided_offset: 4,
    };
    let route = |lobes| {
        MaterialPassInfo::for_authored(
            &MaterialShaderRender::Pbr {
                lobes,
                system_uniforms: uniforms,
            },
            MaterialSurfaceState::default(),
        )
        .unwrap()
        .passes
    };
    assert!(route(MaterialPbrLobes::default()).contains(crate::MaterialPassMask::GBUFFER));
    assert!(
        route(MaterialPbrLobes {
            clearcoat: true,
            ..Default::default()
        })
        .contains(crate::MaterialPassMask::GBUFFER)
    );
    assert!(
        route(MaterialPbrLobes {
            clearcoat: true,
            sheen: true,
            ..Default::default()
        })
        .contains(crate::MaterialPassMask::FORWARD_PBR)
    );
    assert!(
        route(MaterialPbrLobes {
            specular: true,
            ..Default::default()
        })
        .contains(crate::MaterialPassMask::FORWARD_PBR)
    );
    assert!(
        route(MaterialPbrLobes {
            transmission: true,
            ..Default::default()
        })
        .contains(crate::MaterialPassMask::FORWARD_TRANSMISSIVE)
    );
}
