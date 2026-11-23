//! Publishing: every stored material's layout and own values, refreshed when
//! the material changes and gone with it, and nothing marked in between.

use acacia_core::{AlphaMode, AssetId, AssetRef, MaterialPipelineKind, TextureColorSpace};
use acacia_ecs::{IntoSystem, System, World};
use acacia_render::material::{
    MaterialInstanceTexture, MaterialProperty, MaterialPropertyKind, MaterialShader, MaterialTextureBinding,
};
use acacia_render3d::{MaterialPropertyKey, pbr_material_keys, unlit_material_keys};
use acacia_rhi::ShaderStages;
use acacia_value::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

use super::*;
use crate::{AuthoredMaterialAsset, PbrMaterial, UnlitMaterial};

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(MaterialBindingLayouts::new());
    world.insert_resource(PublishedMaterials::default());
    world.insert_resource(MaterialStore::new());
    world.insert_resource(AuthoredMaterialStore::new());
    world
}

fn publish(world: &mut World) {
    let mut system = publish_material_layouts.into_system();
    system.initialize(world);
    system.run(world);
}

fn value(world: &World, material: MaterialId, key: MaterialPropertyKey) -> Option<[f32; 4]> {
    let layouts = world.resource::<MaterialBindingLayouts>();
    layouts
        .material_value(material, key)
        .map(|words| words.map(f32::from_bits))
}

/// A project material of a color `tint` at byte 16 and a texture `foam`,
/// its uniform words counting up from `first`.
fn authored(first: f32) -> AuthoredMaterialAsset {
    let texture = AssetRef::new(AssetId::new());
    AuthoredMaterialAsset::new(
        Arc::new(acacia_render::engine::material_instance_from_data(
            acacia_render::engine::MaterialInstanceData {
                surface: None,
                shader: AssetRef::new(AssetId::new()),
                shader_descriptor_digest: [3; 32],
                value_digest: [4; 32],
                uniform_words: (0..8u8).map(|word| (first + f32::from(word)).to_bits()).collect(),
                textures: vec![MaterialInstanceTexture {
                    name: "foam".to_string(),
                    binding: 1,
                    sampler_binding: 2,
                    color_space: TextureColorSpace::Srgb,
                    texture,
                }],
            },
        )),
        Arc::new(MaterialShader {
            schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
            shader: AssetRef::new(AssetId::new()),
            abi_digest: [1; 32],
            interface_digest: [2; 32],
            descriptor_digest: [3; 32],
            uniform_size: 32,
            uniform_visibility: ShaderStages::FRAGMENT,
            properties: vec![
                MaterialProperty::uniform("glow", MaterialPropertyKind::Float, 4, Value::from_f32(0.0)),
                MaterialProperty::uniform("tint", MaterialPropertyKind::Color, 16, Value::from_f32(0.0)),
                MaterialProperty::texture_binding(
                    "foam",
                    texture.id(),
                    MaterialTextureBinding {
                        binding: 1,
                        sampler_binding: 2,
                        visibility: ShaderStages::FRAGMENT,
                        color_space: TextureColorSpace::Srgb,
                    },
                ),
            ],
            samplers: Vec::new(),
            render: acacia_render::material::MaterialShaderRender::Passes { passes: Vec::new() },
        }),
        Arc::new(acacia_shader::engine::new_shader(acacia_shader::VariantKey::new(
            "project://layouts",
            BTreeSet::new(),
        ))),
        vec![None],
    )
}

#[test]
fn a_built_in_material_publishes_its_kind_and_its_own_values() {
    let mut world = world();
    let pbr = MaterialId(AssetId::new());
    let cutout = MaterialId(AssetId::new());
    let mut store = world.resource_mut::<MaterialStore>();
    store.insert(pbr, PbrMaterial::default().with_roughness(0.25));
    store.insert(
        cutout,
        UnlitMaterial::default().with_alpha_mode(AlphaMode::Cutoff(0.75)),
    );
    publish(&mut world);

    {
        let layouts = world.resource::<MaterialBindingLayouts>();
        for (material, kind) in [(pbr, MaterialPipelineKind::Pbr), (cutout, MaterialPipelineKind::Unlit)] {
            assert_eq!(
                layouts.layout(material).unwrap().signature(),
                layouts.builtin_layout(kind).signature()
            );
        }
    }
    assert_eq!(
        value(&world, pbr, pbr_material_keys::ROUGHNESS),
        Some([0.25, 0.0, 0.0, 0.0])
    );
    assert_eq!(value(&world, pbr, pbr_material_keys::ALPHA_CUTOFF), Some([0.0; 4]));
    assert_eq!(value(&world, pbr, pbr_material_keys::ALBEDO_TEXTURE), None);
    assert_eq!(
        value(&world, cutout, unlit_material_keys::ALPHA_CUTOFF),
        Some([0.75, 0.0, 0.0, 0.0])
    );
}

#[test]
fn an_edited_or_replaced_material_publishes_its_new_values() {
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let roughness = |world: &World| value(world, material, pbr_material_keys::ROUGHNESS).unwrap()[0];
    world
        .resource_mut::<MaterialStore>()
        .insert(material, PbrMaterial::default().with_roughness(0.25));
    publish(&mut world);
    assert_eq!(roughness(&world), 0.25);

    world
        .resource_mut::<MaterialStore>()
        .get_mut::<PbrMaterial>(material)
        .unwrap()
        .set_roughness(0.5);
    publish(&mut world);
    assert_eq!(roughness(&world), 0.5);

    world
        .resource_mut::<MaterialStore>()
        .insert(material, PbrMaterial::default().with_roughness(0.75));
    publish(&mut world);
    assert_eq!(roughness(&world), 0.75);
}

/// Whether a system that runs after each publishing saw the layouts and the
/// published identities changed.
#[derive(Default)]
struct Seen(Vec<(bool, bool)>);

impl Resource for Seen {}

fn look(
    layouts: Option<Res<'_, MaterialBindingLayouts>>,
    published: Res<'_, PublishedMaterials>,
    mut seen: ResMut<'_, Seen>,
) {
    let layouts = layouts.is_some_and(|layouts| layouts.is_changed());
    seen.0.push((layouts, published.is_changed()));
}

/// Frame after frame of one publishing system, as the schedule runs it, and
/// what [`look`] saw after each.
fn frames(world: &mut World) -> impl FnMut(&mut World) -> (bool, bool) + use<> {
    world.insert_resource(Seen::default());
    let mut publish = publish_material_layouts.into_system();
    let mut look = look.into_system();
    publish.initialize(world);
    look.initialize(world);
    move |world| {
        publish.run(world);
        look.run(world);
        *world.resource::<Seen>().0.last().unwrap()
    }
}

fn published(world: &World, material: MaterialId) -> bool {
    world.resource::<MaterialBindingLayouts>().layout(material).is_some()
}

#[test]
fn a_frame_that_changes_no_material_store_marks_nothing_and_any_change_is_published() {
    let mut world = world();
    let mut frame = frames(&mut world);
    let builtin = MaterialId(AssetId::new());
    let project = MaterialId(AssetId::new());
    let roughness = |world: &World| value(world, builtin, pbr_material_keys::ROUGHNESS).unwrap()[0];
    frame(&mut world);
    assert_eq!(frame(&mut world), (false, false));

    world
        .resource_mut::<MaterialStore>()
        .insert(builtin, PbrMaterial::default().with_roughness(0.25));
    assert_eq!(frame(&mut world), (true, true));
    assert_eq!(roughness(&world), 0.25);
    assert_eq!(frame(&mut world), (false, false));

    world
        .resource_mut::<AuthoredMaterialStore>()
        .insert(project, authored(1.0));
    assert_eq!(frame(&mut world), (true, true));
    assert!(published(&world, project));
    assert_eq!(frame(&mut world), (false, false));

    world
        .resource_mut::<MaterialStore>()
        .get_mut::<PbrMaterial>(builtin)
        .unwrap()
        .set_roughness(0.5);
    assert_eq!(frame(&mut world), (true, true));
    assert_eq!(roughness(&world), 0.5);
    assert_eq!(frame(&mut world), (false, false));

    world.resource_mut::<AuthoredMaterialStore>().retain(|_| false);
    assert_eq!(frame(&mut world), (true, true));
    assert!(!published(&world, project));
    assert_eq!(frame(&mut world), (false, false));

    world.resource_mut::<MaterialStore>().remove(builtin);
    assert_eq!(frame(&mut world), (true, true));
    assert!(!published(&world, builtin));
    assert_eq!(frame(&mut world), (false, false));
}

#[test]
fn a_store_that_comes_or_goes_brings_and_takes_its_materials() {
    let mut world = world();
    let builtin = MaterialId(AssetId::new());
    let project = MaterialId(AssetId::new());
    world
        .resource_mut::<MaterialStore>()
        .insert(builtin, PbrMaterial::default());
    world
        .resource_mut::<AuthoredMaterialStore>()
        .insert(project, authored(1.0));
    let builtins = world.remove_resource::<MaterialStore>().unwrap();
    let projects = world.remove_resource::<AuthoredMaterialStore>().unwrap();
    let mut frame = frames(&mut world);
    let mut held = |world: &mut World| {
        frame(world);
        [builtin, project].map(|material| published(world, material))
    };
    assert_eq!(held(&mut world), [false, false]);
    world.insert_resource(builtins);
    assert_eq!(held(&mut world), [true, false]);
    world.insert_resource(projects);
    for _ in 0..2 {
        assert_eq!(held(&mut world), [true, true]);
    }
    let builtins = world.remove_resource::<MaterialStore>().unwrap();
    assert_eq!(held(&mut world), [false, true]);
    world.insert_resource(builtins);
    for _ in 0..2 {
        assert_eq!(held(&mut world), [true, true]);
    }
    world.remove_resource::<AuthoredMaterialStore>();
    assert_eq!(held(&mut world), [true, false]);
}

#[test]
fn layouts_that_come_after_the_stores_hold_every_material() {
    let mut world = world();
    let builtin = MaterialId(AssetId::new());
    world
        .resource_mut::<MaterialStore>()
        .insert(builtin, PbrMaterial::default());
    let layouts = world.remove_resource::<MaterialBindingLayouts>().unwrap();
    let mut frame = frames(&mut world);
    frame(&mut world);
    world.insert_resource(layouts);
    frame(&mut world);
    assert!(published(&world, builtin));
}

#[test]
fn a_project_material_publishes_its_shader_layout_and_leaves_with_its_store_entry() {
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let builtin = MaterialId(AssetId::new());
    let asset = authored(1.0);
    let signature = MaterialBindingLayout::from_shader(&asset.shader).signature();
    world
        .resource_mut::<AuthoredMaterialStore>()
        .insert(material, asset.clone());
    world
        .resource_mut::<MaterialStore>()
        .insert(builtin, UnlitMaterial::default());
    publish(&mut world);
    let tint = MaterialPropertyKey::new("tint");
    let glow = MaterialPropertyKey::new("glow");
    assert_eq!(value(&world, material, tint), Some([5.0, 6.0, 7.0, 8.0]));
    assert_eq!(value(&world, material, glow), Some([2.0, 0.0, 0.0, 0.0]));
    assert_eq!(value(&world, material, MaterialPropertyKey::new("foam")), None);

    let mut replacement = authored(11.0);
    replacement.shader = asset.shader.clone();
    world
        .resource_mut::<AuthoredMaterialStore>()
        .insert(material, replacement);
    publish(&mut world);
    assert_eq!(value(&world, material, tint), Some([15.0, 16.0, 17.0, 18.0]));
    {
        let layouts = world.resource::<MaterialBindingLayouts>();
        assert_eq!(layouts.layout(material).unwrap().signature(), signature);
        assert_eq!((layouts.material_count(), layouts.layout_count()), (2, 5));
    }

    world.resource_mut::<AuthoredMaterialStore>().retain(|_| false);
    publish(&mut world);
    {
        let layouts = world.resource::<MaterialBindingLayouts>();
        assert!(layouts.layout(material).is_none());
        assert_eq!((layouts.material_count(), layouts.layout_count()), (1, 4));
    }
    world.resource_mut::<MaterialStore>().remove(builtin);
    publish(&mut world);
    assert_eq!(world.resource::<MaterialBindingLayouts>().material_count(), 0);
}
