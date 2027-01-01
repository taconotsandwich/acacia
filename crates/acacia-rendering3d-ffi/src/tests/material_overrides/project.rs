//! The reads behind a generated project material class.

use acacia_core::{AssetRef, TextureColorSpace};
use acacia_image::Texture;
use acacia_material::{AuthoredMaterialAsset, AuthoredMaterialStore};
use acacia_render::material::{MaterialInstanceTexture, MaterialShader};
use acacia_shader::VariantKey;
use std::collections::BTreeSet;
use std::sync::Arc;

use super::*;

fn drawn_float(entity: FfiEntity, name: &str) -> Result<f32, StatusCode> {
    let mut words = [0u32; 1];
    // SAFETY: `words` is a live, unaliased buffer of one value.
    let status = unsafe { acacia_project_material_get_uniform(entity, key(name), FLOAT, words.as_mut_ptr(), 1) };
    match status {
        StatusCode::Ok => Ok(f32::from_bits(words[0])),
        status => Err(status),
    }
}

fn drawn_texture(entity: FfiEntity, name: &str) -> Result<TextureRef, StatusCode> {
    let mut texture = FfiTextureRef::from(TextureRef::nil());
    match acacia_project_material_get_texture(entity, key(name), Out::from(&mut texture)) {
        StatusCode::Ok => Ok(texture_ref("texture", Some(&texture)).unwrap()),
        status => Err(status),
    }
}

/// A project material with the textures `foam` and `ripple`, its instance
/// naming `foam` only.
fn textured(foam: AssetRef<Texture>) -> AuthoredMaterialAsset {
    AuthoredMaterialAsset::new(
        Arc::new(acacia_render::engine::material_instance_from_data(
            acacia_render::engine::MaterialInstanceData {
                surface: None,
                shader: AssetRef::new(AssetId::new()),
                shader_descriptor_digest: [3; 32],
                value_digest: [4; 32],
                uniform_words: Vec::new(),
                textures: vec![MaterialInstanceTexture {
                    name: "foam".to_string(),
                    binding: 1,
                    sampler_binding: 2,
                    color_space: TextureColorSpace::Srgb,
                    texture: foam,
                }],
            },
        )),
        Arc::new(MaterialShader {
            schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
            shader: AssetRef::new(AssetId::new()),
            abi_digest: [1; 32],
            interface_digest: [2; 32],
            descriptor_digest: [3; 32],
            uniform_size: 0,
            uniform_visibility: acacia_rhi::ShaderStages::FRAGMENT,
            properties: Vec::new(),
            samplers: Vec::new(),
            render: acacia_render::material::MaterialShaderRender::Passes { passes: Vec::new() },
        }),
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "project://drawn",
            BTreeSet::new(),
        ))),
        vec![None],
    )
}

#[test]
fn a_drawn_uniform_is_the_override_or_the_materials_own() {
    with_mesh(scene::project(), |entity| {
        assert_eq!(drawn_float(entity, "roughness"), Ok(0.25));
        assert_eq!(set_float(entity, "roughness", 0.5), StatusCode::Ok);
        assert_eq!(drawn_float(entity, "roughness"), Ok(0.5));
        assert_eq!(drawn_float(entity, "tint"), Err(StatusCode::InvalidArgument));
        assert_eq!(
            acacia_material_overrides_clear(entity, key("roughness")),
            StatusCode::Ok
        );
        assert_eq!(drawn_float(entity, "roughness"), Ok(0.25));
    });
}

#[test]
fn a_material_that_has_not_loaded_reads_only_what_was_set() {
    with_mesh(MaterialId(AssetId::new()), |entity| {
        assert_eq!(drawn_float(entity, "roughness"), Err(StatusCode::InternalError));
        assert_eq!(peek_last_error(), "the renderer's material has not loaded");
        assert_eq!(drawn_texture(entity, "foam"), Err(StatusCode::InternalError));
        assert_eq!(set_float(entity, "roughness", 0.5), StatusCode::Ok);
        assert_eq!(drawn_float(entity, "roughness"), Ok(0.5));
    });
}

#[test]
fn a_drawn_texture_is_the_override_or_the_materials_own() {
    crate::register();
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let foam = AssetRef::<Texture>::new(AssetId::new());
    let mut store = AuthoredMaterialStore::new();
    store.insert(material, textured(foam));
    world.insert_resource(store);
    let layout = acacia_render::material::MaterialBindingLayout::from_rows(
        acacia_render::material::PROJECT_MATERIAL_BINDING_DOMAIN,
        &[
            ("foam", MaterialPropertyKind::Texture),
            ("ripple", MaterialPropertyKind::Texture),
        ],
    );
    world
        .resource_mut::<MaterialBindingLayouts>()
        .publish(material, layout, |_, _| [0; 4]);
    let entity = FfiEntity::from(scene::spawn(&mut world, material));
    enter_world(&mut world, |_| {
        assert_eq!(drawn_texture(entity, "foam"), Ok(TextureRef::from(foam)));
        assert_eq!(drawn_texture(entity, "ripple"), Ok(TextureRef::nil()));
        let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(7));
        let ffi = FfiTextureRef::from(runtime);
        assert_eq!(
            acacia_material_overrides_set_texture(entity, key("foam"), Some(&ffi)),
            StatusCode::Ok
        );
        assert_eq!(drawn_texture(entity, "foam"), Ok(runtime));
        assert_eq!(
            acacia_project_material_get_texture(entity, key("foam"), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_texture: null pointer");
    })
    .expect("no world is bound");
}
