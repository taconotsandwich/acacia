//! Per-object bindings: made once, written in place, rebuilt when a texture
//! changes, and gone with the overrides. Overrides change values and never
//! the material's routing.

use acacia_core::engine::EntityBits;
use acacia_core::engine::texture_ref_from_parts;
use acacia_core::{FilterMode, TextureWrapMode};
use acacia_ecs::{IntoSystem, Res, ResMut, System};
use acacia_gpu::{RuntimeRenderTextureRegistry, RuntimeTextureRegistry, TextureFormat};
use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageFormat, ImageLoader};
use acacia_render::material::{MaterialBindingLayout, MaterialPropertyKind};
use acacia_render3d::engine::{
    MaterialBindingLayouts, MaterialOverridesState, apply_clear, apply_set, bind_material_overrides, check_set_texture,
    check_set_uniform, install_material_overrides, property_check, world_renderer_material,
};
use acacia_render3d::{
    BillboardRenderer, Decal, InstanceTable, MaterialOverrides, MeshRenderer, ObjectUniformTable, pbr_material_keys,
    stylized_material_keys, unlit_material_keys,
};
use acacia_rhi::GraphicsLimits;

use super::*;
use crate::engine::MaterialEngine;
use crate::material::{MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SPECULAR, MATERIAL_FLAG_TRANSMISSION};
use crate::project_material::tests::keyed_asset;
use crate::systems::{PublishedMaterials, publish_material_layouts};
use crate::{ShadingModel, StylizedMaterialUniforms};

/// A 1x1 RGBA8 ATEX image of `value` gray.
fn atex(value: u8) -> Vec<u8> {
    let mut bytes = ATEX_MAGIC.to_vec();
    for word in [ATEX_VERSION, 1, 1, ImageFormat::Rgba8.stable_id(), 1, 4] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(&[value, value, value, 255]);
    bytes
}

/// What `prepare_object_materials` reads, on a real device.
struct Scene {
    world: World,
}

fn scene() -> Option<Scene> {
    let gpu = acacia_gpu_test_support::linked_gpu()?;
    let mut bind_groups = BindGroupStore::new();
    let mut textures = TextureStore::new();
    let defaults = DefaultMaterialBindGroups {
        empty: GpuBindGroupId::PLACEHOLDER,
        unlit: GpuBindGroupId::PLACEHOLDER,
        lit: GpuBindGroupId::PLACEHOLDER,
        pbr: GpuBindGroupId::PLACEHOLDER,
        stylized: GpuBindGroupId::PLACEHOLDER,
        camera_layout: GpuBindGroupLayoutId::PLACEHOLDER,
        media_camera_layout: GpuBindGroupLayoutId::PLACEHOLDER,
        empty_layout: GpuBindGroupLayoutId::PLACEHOLDER,
        unlit_layout: UnlitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        lit_layout: LitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        pbr_layout: PbrMaterial::bind_group_layout(&gpu, &mut bind_groups),
        stylized_layout: StylizedMaterial::bind_group_layout(&gpu, &mut bind_groups),
        model_layout: acacia_render3d::create_instance_table_layout(&gpu, &mut bind_groups),
        white_texture: crate::create_white_fallback_texture(&gpu, &mut textures),
        material_sampler: GpuSamplerId::PLACEHOLDER,
    };
    let mut server = AssetServer::new();
    server.register_loader(ImageLoader);
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<Decal>("Decal");
    install_material_overrides(&mut world);
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(SamplerCache::new());
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(defaults);
    world.insert_resource(MaterialStore::new());
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(RuntimeRenderTextureRegistry::new());
    world.insert_resource(server);
    world.insert_resource(PublishedMaterials::default());
    world.insert_resource(ObjectMaterialStore::default());
    world.insert_resource(ObjectUniformTable::new());
    world.insert_resource(InstanceTable::new());
    Some(Scene { world })
}

impl Scene {
    fn material(&mut self, material: impl Material) -> MaterialId {
        let id = MaterialId(AssetId::new());
        self.world.resource_mut::<MaterialStore>().insert(id, material);
        id
    }

    fn mesh(&mut self, material: MaterialId) -> Entity {
        let entity = self.world.spawn();
        self.world
            .insert(entity, MeshRenderer::default().with_material(material.into()));
        entity
    }

    /// Publish the layouts, judge the held writes and prepare the bindings,
    /// as one frame does.
    fn frame(&mut self) {
        let mut publish = publish_material_layouts.into_system();
        publish.initialize(&mut self.world);
        publish.run(&mut self.world);
        bind_material_overrides(&mut self.world);
        prepare_object_materials(&mut self.world);
    }

    fn set(&mut self, entity: Entity, key: MaterialPropertyKey, value: MaterialOverrideValue) {
        let material = world_renderer_material(&self.world, entity).unwrap();
        let property = {
            let layouts = self.world.resource::<MaterialBindingLayouts>();
            property_check(&layouts, material, key, value.kind()).unwrap()
        };
        let overrides = &mut *self.world.get_component_mut::<MaterialOverrides>(entity).unwrap();
        let write = match value {
            MaterialOverrideValue::Uniform { kind, words } => check_set_uniform(overrides, property, key, kind, words),
            MaterialOverrideValue::Texture(texture) => check_set_texture(overrides, property, key, texture),
        };
        apply_set(overrides, write.unwrap());
    }

    fn set_float(&mut self, entity: Entity, key: MaterialPropertyKey, value: f32) {
        self.set(entity, key, float(value));
    }

    fn set_color(&mut self, entity: Entity, key: MaterialPropertyKey, value: [f32; 4]) {
        let words = value.map(f32::to_bits);
        let kind = MaterialPropertyKind::Color;
        self.set(entity, key, MaterialOverrideValue::Uniform { kind, words });
    }

    fn set_texture(&mut self, entity: Entity, key: MaterialPropertyKey, parts: TextureRefParts) {
        let texture = texture_ref_from_parts(parts);
        self.set(entity, key, MaterialOverrideValue::Texture(texture));
    }

    fn clear(&mut self, entity: Entity, key: MaterialPropertyKey) {
        let overrides = &mut *self.world.get_component_mut::<MaterialOverrides>(entity).unwrap();
        apply_clear(overrides, key);
    }

    fn bind_group(&self, entity: Entity, material: MaterialId) -> Option<GpuBindGroupId> {
        self.world
            .resource::<ObjectMaterialStore>()
            .bind_group(entity, material)
    }

    fn override_slot(&self, entity: Entity) -> Option<u32> {
        self.world.resource::<ObjectUniformTable>().slot_of(entity)
    }

    fn instance_override_slot(&self, entity: Entity) -> u32 {
        self.world.resource::<InstanceTable>().override_slot_of(entity)
    }

    fn read<T>(&self, entity: Entity, read: impl FnOnce(&ObjectMaterial) -> T) -> T {
        read(&self.world.resource::<ObjectMaterialStore>().entries[&entity])
    }

    fn uniforms(&self, entity: Entity) -> Vec<u8> {
        if let Some(bytes) = self.world.resource::<ObjectUniformTable>().bytes(entity) {
            return bytes.to_vec();
        }
        self.read(entity, |object| object.gpu.as_ref().unwrap().uniforms.clone())
    }

    /// The texture `slot` binds, and whether the shader samples it.
    fn bound(&self, entity: Entity, slot: usize) -> (GpuTextureId, bool) {
        self.read(entity, |object| {
            let BoundTextures::Builtin(mut bindings) = object.gpu.as_ref().unwrap().textures.clone() else {
                panic!("a built-in material binds built-in slots");
            };
            let binding = bindings.slot_mut(slot).unwrap();
            (binding.texture, binding.ready)
        })
    }

    fn sampler(&self, entity: Entity, slot: usize) -> GpuSamplerId {
        self.read(entity, |object| {
            let BoundTextures::Builtin(mut bindings) = object.gpu.as_ref().unwrap().textures.clone() else {
                panic!("a built-in material binds built-in slots");
            };
            bindings.slot_mut(slot).unwrap().sampler
        })
    }

    fn reported(&self, entity: Entity) -> usize {
        self.read(entity, |object| object.reported.len())
    }

    fn white(&self) -> GpuTextureId {
        self.world.resource::<DefaultMaterialBindGroups>().white_texture
    }
}

fn float(value: f32) -> MaterialOverrideValue {
    MaterialOverrideValue::Uniform {
        kind: MaterialPropertyKind::Float,
        words: [value.to_bits(), 0, 0, 0],
    }
}

/// The set of `key` alone, checked against the layout of `material`.
fn overriding(
    layouts: &MaterialBindingLayouts,
    material: MaterialId,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
    words: [u32; 4],
) -> MaterialOverrides {
    let mut overrides = MaterialOverrides::default();
    let property = property_check(layouts, material, key, kind).unwrap();
    let write = check_set_uniform(&overrides, property, key, kind, words);
    apply_set(&mut overrides, write.unwrap());
    overrides
}

/// The derived copy of `material` under the one float override.
fn derived_pbr(material: &PbrMaterial, key: MaterialPropertyKey, value: f32) -> PbrMaterial {
    let id = MaterialId(AssetId::new());
    let mut layouts = MaterialBindingLayouts::new();
    layouts.publish_builtin(id, MaterialPipelineKind::Pbr, |_, _| [0; 4]);
    let words = [value.to_bits(), 0, 0, 0];
    let overrides = overriding(&layouts, id, key, MaterialPropertyKind::Float, words);
    let mut derived = material.clone();
    apply_builtin_uniforms(&mut derived, material, MaterialOverridesState::of(&overrides).entries());
    derived
}

#[test]
fn an_authored_objects_values_are_its_materials_with_the_overrides_over_them() {
    let (material, entity) = (MaterialId(AssetId::new()), Entity::new(3, 1));
    let asset = keyed_asset();
    let mut layouts = MaterialBindingLayouts::new();
    layouts.publish(material, MaterialBindingLayout::from_shader(&asset.shader), |_, _| {
        [0; 4]
    });
    let tint = MaterialPropertyKey::new("tint");
    let words = [0.25f32, 0.5, 0.75, 1.0].map(f32::to_bits);
    let overrides = overriding(&layouts, material, tint, MaterialPropertyKind::Color, words);
    let mut object = ObjectMaterial::new(material);
    let entries = MaterialOverridesState::of(&overrides).entries();
    object
        .update(material, &MaterialSource::Authored(&asset), entries)
        .unwrap();
    let mut store = ObjectMaterialStore::default();
    store.entries.insert(entity, object);
    assert!(
        store.authored_values(entity, material).is_none(),
        "it has no bindings of its own"
    );

    let binding = ResolvedTextureBinding {
        texture: GpuTextureId::PLACEHOLDER,
        sampler: GpuSamplerId::PLACEHOLDER,
        ready: true,
    };
    store.entries.get_mut(&entity).unwrap().gpu = Some(ObjectGpu {
        buffer: None,
        bind_group: GpuBindGroupId::PLACEHOLDER,
        layout: GpuBindGroupLayoutId::PLACEHOLDER,
        textures: BoundTextures::Authored(vec![binding]),
        uniforms: Vec::new(),
    });
    let values = store.authored_values(entity, material).unwrap();
    assert_eq!(values.words[..4], [0; 4]);
    assert_eq!(values.words[4..], words);
    assert_eq!(values.textures, [binding]);
    let another = MaterialId(AssetId::new());
    assert!(store.authored_values(entity, another).is_none());
    assert!(store.authored_values(Entity::new(3, 2), material).is_none());
}

#[test]
fn a_value_change_writes_the_uniform_in_place_and_clearing_frees_the_bindings() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(UnlitMaterial::default());
    let (tinted, plain) = (scene.mesh(material), scene.mesh(material));
    scene.set_color(tinted, unlit_material_keys::BASE_COLOR, [1.0, 0.0, 0.0, 1.0]);
    scene.frame();

    // Uniform-only built-in overrides live in ObjectUniformTable and keep the
    // material's shared bind group.
    assert!(scene.bind_group(tinted, material).is_none());
    let first = scene.override_slot(tinted).unwrap();
    assert_ne!(first, 0);
    assert_eq!(scene.instance_override_slot(tinted), first);
    assert!(scene.override_slot(plain).is_none());
    assert_eq!(scene.instance_override_slot(plain), 0);
    let red = scene.uniforms(tinted);

    scene.frame();
    assert_eq!(scene.override_slot(tinted), Some(first));
    assert_eq!(scene.uniforms(tinted), red);

    scene.set_color(tinted, unlit_material_keys::BASE_COLOR, [0.0, 0.0, 1.0, 1.0]);
    scene.frame();
    assert_eq!(scene.override_slot(tinted), Some(first));
    assert_eq!(scene.instance_override_slot(tinted), first);
    assert_ne!(scene.uniforms(tinted), red);

    scene.clear(tinted, unlit_material_keys::BASE_COLOR);
    scene.frame();
    assert!(scene.world.resource::<ObjectMaterialStore>().entries.is_empty());
    assert!(scene.world.resource::<ObjectUniformTable>().is_empty());
    assert_eq!(scene.instance_override_slot(tinted), 0);
}

/// Which of the resources the preparation draws from a system that runs after
/// it saw changed.
#[derive(Default)]
struct Seen(Vec<[bool; 7]>);

impl Resource for Seen {}

#[expect(clippy::too_many_arguments, reason = "one for each resource the preparation takes")]
fn look(
    gpu: Res<'_, GpuDevice>,
    buffers: Res<'_, BufferStore>,
    bind_groups: Res<'_, BindGroupStore>,
    textures: Res<'_, TextureStore>,
    samplers: Res<'_, SamplerCache>,
    materials: Res<'_, MaterialBindGroupStore>,
    objects: Res<'_, ObjectMaterialStore>,
    mut seen: ResMut<'_, Seen>,
) {
    seen.0.push([
        gpu.is_changed(),
        buffers.is_changed(),
        bind_groups.is_changed(),
        textures.is_changed(),
        samplers.is_changed(),
        materials.is_changed(),
        objects.is_changed(),
    ]);
}

#[test]
fn a_frame_without_overrides_marks_nothing_and_the_last_override_is_still_cleaned_up() {
    let Some(mut scene) = scene() else {
        return;
    };
    scene.world.insert_resource(Seen::default());
    let mut look = look.into_system();
    look.initialize(&mut scene.world);
    let mut frame = |scene: &mut Scene| {
        scene.frame();
        look.run(&mut scene.world);
        *scene.world.resource::<Seen>().0.last().unwrap()
    };
    let material = scene.material(UnlitMaterial::default());
    let entity = scene.mesh(material);
    frame(&mut scene);
    assert_eq!(frame(&mut scene), [false; 7]);

    scene.set_color(entity, unlit_material_keys::BASE_COLOR, [1.0, 0.0, 0.0, 1.0]);
    frame(&mut scene);
    assert!(scene.override_slot(entity).is_some());
    assert!(scene.bind_group(entity, material).is_none());

    // An unchanged frame with uniform-only overrides touches none of the GPU
    // or object stores.
    assert_eq!(frame(&mut scene), [false; 7]);

    scene.clear(entity, unlit_material_keys::BASE_COLOR);
    frame(&mut scene);
    assert!(scene.world.resource::<ObjectMaterialStore>().entries.is_empty());
    assert!(scene.world.resource::<ObjectUniformTable>().is_empty());
    assert_eq!(scene.instance_override_slot(entity), 0);
    assert_eq!(frame(&mut scene), [false; 7]);
}

#[test]
fn a_dead_entity_and_a_gone_material_leave_no_bindings() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(UnlitMaterial::default());
    let entities = [scene.mesh(material), scene.mesh(material)];
    for entity in entities {
        scene.set_color(entity, unlit_material_keys::BASE_COLOR, [1.0, 0.0, 0.0, 1.0]);
    }
    scene.frame();
    let slots = entities.map(|entity| scene.override_slot(entity).unwrap());
    assert_ne!(slots[0], slots[1]);

    scene.world.despawn(entities[0]);
    scene.frame();
    assert!(scene.override_slot(entities[0]).is_none());
    assert_eq!(scene.instance_override_slot(entities[0]), 0);
    assert_eq!(scene.override_slot(entities[1]), Some(slots[1]));

    scene.world.resource_mut::<MaterialStore>().remove(material);
    scene.frame();
    assert!(scene.world.resource::<ObjectMaterialStore>().entries.is_empty());
    assert!(scene.world.resource::<ObjectUniformTable>().is_empty());
    assert_eq!(scene.instance_override_slot(entities[1]), 0);
}

#[test]
fn a_changed_material_shows_through_the_properties_that_are_not_overridden() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(PbrMaterial::default());
    let entity = scene.mesh(material);
    scene.set_float(entity, pbr_material_keys::ROUGHNESS, 0.125);
    scene.frame();
    let slot = scene.override_slot(entity);
    assert!(slot.is_some());

    let replacement = PbrMaterial {
        metallic: 0.75,
        roughness: 0.9,
        ..PbrMaterial::default()
    };
    scene
        .world
        .resource_mut::<MaterialStore>()
        .insert(material, replacement.clone());
    scene.frame();
    let expected = PbrMaterial {
        roughness: 0.125,
        ..replacement
    };
    assert_eq!(
        scene.uniforms(entity),
        bytemuck::bytes_of(&expected.to_uniforms_with_texture_flags(0))
    );
    assert_eq!(scene.override_slot(entity), slot);

    scene
        .world
        .resource_mut::<MaterialStore>()
        .get_mut::<PbrMaterial>(material)
        .unwrap()
        .metallic = 0.25;
    scene.frame();
    let expected = PbrMaterial {
        metallic: 0.25,
        ..expected
    };
    assert_eq!(
        scene.uniforms(entity),
        bytemuck::bytes_of(&expected.to_uniforms_with_texture_flags(0))
    );
}

#[test]
fn a_material_of_another_kind_under_the_same_id_drops_the_old_overrides() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(UnlitMaterial::default());
    let entity = scene.mesh(material);
    scene.set_color(entity, unlit_material_keys::BASE_COLOR, [1.0, 0.0, 0.0, 1.0]);
    scene.frame();
    assert!(scene.override_slot(entity).is_some());

    scene
        .world
        .resource_mut::<MaterialStore>()
        .insert(material, StylizedMaterial::default());
    scene.frame();
    assert!(scene.override_slot(entity).is_none());
    assert_eq!(scene.instance_override_slot(entity), 0);

    scene.set_color(entity, stylized_material_keys::BASE_COLOR, [0.0, 1.0, 0.0, 1.0]);
    scene.frame();
    assert!(scene.override_slot(entity).is_some());
    assert_eq!(
        scene.uniforms(entity).len(),
        std::mem::size_of::<StylizedMaterialUniforms>()
    );
}

#[test]
fn billboards_draw_their_overrides_and_decals_keep_no_bindings() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(UnlitMaterial::default());
    let billboard = scene.world.spawn();
    scene
        .world
        .insert(billboard, BillboardRenderer::default().with_material(material.into()));
    let decal = scene.world.spawn();
    scene
        .world
        .insert(decal, Decal::default().with_material(material.into()));
    for entity in [billboard, decal] {
        scene.set_color(entity, unlit_material_keys::BASE_COLOR, [1.0, 0.0, 0.0, 1.0]);
    }
    scene.frame();
    assert!(scene.override_slot(billboard).is_some());
    assert!(scene.bind_group(billboard, material).is_none());
    assert!(scene.override_slot(decal).is_none());
    assert!(scene.bind_group(decal, material).is_none());
}

#[test]
fn an_ior_override_reaches_the_uniform_and_leaves_lobes_and_routing_to_the_material() {
    let plain = PbrMaterial::default();
    let specular = PbrMaterial {
        lobe_flags: MATERIAL_FLAG_SPECULAR,
        ..PbrMaterial::default()
    };
    for material in [plain, specular] {
        let derived = derived_pbr(&material, pbr_material_keys::IOR, 1.9);
        assert_eq!(derived.lobe_flags, material.lobe_flags);
        assert_eq!(derived.pass_info(), material.pass_info());
        assert_eq!(derived.shading_path(), material.shading_path());
        let expected = PbrMaterial { ior: 1.9, ..material };
        let uniforms = derived.to_uniforms_with_texture_flags(0);
        assert_eq!(uniforms.ior, 1.9);
        assert_eq!(
            bytemuck::bytes_of(&uniforms),
            bytemuck::bytes_of(&expected.to_uniforms_with_texture_flags(0))
        );
    }
}

#[test]
fn a_lobe_override_never_enables_a_lobe_and_a_cutoff_never_switches_the_alpha_mode() {
    let material = PbrMaterial::default();
    for key in [
        pbr_material_keys::CLEARCOAT,
        pbr_material_keys::TRANSMISSION,
        pbr_material_keys::ANISOTROPY_STRENGTH,
    ] {
        let derived = derived_pbr(&material, key, 0.5);
        assert_eq!(derived.lobe_flags, 0, "{key:?}");
        assert_eq!(derived.pass_info(), material.pass_info(), "{key:?}");
    }
    for (alpha_mode, expected) in [
        (AlphaMode::Opaque, AlphaMode::Opaque),
        (AlphaMode::Blend, AlphaMode::Blend),
        (AlphaMode::Cutoff(0.5), AlphaMode::Cutoff(0.25)),
    ] {
        let material = PbrMaterial {
            alpha_mode,
            ..PbrMaterial::default()
        };
        let derived = derived_pbr(&material, pbr_material_keys::ALPHA_CUTOFF, 0.25);
        assert_eq!(derived.alpha_mode, expected);
    }
}

#[test]
fn an_override_that_breaks_a_diffusion_profile_does_nothing_there() {
    let scattering = PbrMaterial {
        diffusion_profile: Some(Handle::new(AssetId::new())),
        lobe_flags: 0,
        ..PbrMaterial::default()
    };
    let eye = PbrMaterial {
        shading_model: ShadingModel::Eye,
        lobe_flags: MATERIAL_FLAG_CLEARCOAT,
        ..scattering.clone()
    };
    for material in [&scattering, &eye] {
        material.validate_subsurface().unwrap();
    }
    for (material, key, value) in [
        (&scattering, pbr_material_keys::TRANSMISSION, 0.5),
        (&eye, pbr_material_keys::CLEARCOAT, 0.5),
    ] {
        let derived = derived_pbr(material, key, value);
        derived.validate_subsurface().unwrap();
        assert_eq!(
            bytemuck::bytes_of(&derived.to_uniforms_with_texture_flags(0)),
            bytemuck::bytes_of(&material.to_uniforms_with_texture_flags(0)),
            "{key:?}"
        );
    }
    let derived = derived_pbr(&scattering, pbr_material_keys::ROUGHNESS, 0.125);
    assert_eq!(derived.roughness, 0.125);
    let glass = PbrMaterial {
        lobe_flags: MATERIAL_FLAG_TRANSMISSION,
        ..PbrMaterial::default()
    };
    assert_eq!(
        derived_pbr(&glass, pbr_material_keys::TRANSMISSION, 0.5).transmission,
        0.5
    );
}

#[test]
fn an_imported_texture_fills_its_slot_and_stays_in_the_cache_while_it_is_set() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(PbrMaterial::default());
    let entity = scene.mesh(material);
    let image = AssetId::new();
    let _kept = scene
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<Texture>(image, &atex(80));
    scene.set_float(entity, pbr_material_keys::ROUGHNESS, 0.5);
    scene.frame();
    assert!(scene.bind_group(entity, material).is_none());
    let plain_slot = scene.override_slot(entity).unwrap();
    assert_eq!(scene.instance_override_slot(entity), plain_slot);

    scene.set_texture(
        entity,
        pbr_material_keys::NORMAL_TEXTURE,
        TextureRefParts::Texture(image),
    );
    scene.frame();
    assert!(scene.override_slot(entity).is_none());
    assert_eq!(scene.instance_override_slot(entity), 0);
    let textured = scene.bind_group(entity, material).unwrap();
    let (normal, ready) = scene.bound(entity, 1);
    assert!(ready);
    assert_ne!(normal, scene.white());
    assert_eq!(
        scene.world.resource::<TextureStore>().format(normal).unwrap(),
        acacia_rhi::TextureFormat::Rgba8Unorm,
        "a normal map uploads in the color space of its slot"
    );
    assert_eq!(scene.bound(entity, 0), (scene.white(), false));

    cleanup(&mut scene.world);
    assert!(scene.world.resource::<TextureStore>().view(normal).is_ok());
    scene.frame();
    assert_eq!(scene.bind_group(entity, material), Some(textured));

    // Clearing the texture override returns the entity to the shared table and
    // destroys its per-object bind group.
    scene.clear(entity, pbr_material_keys::NORMAL_TEXTURE);
    scene.frame();
    assert!(scene.bind_group(entity, material).is_none());
    assert!(scene.world.resource::<BindGroupStore>().get_group(textured).is_err());
    assert!(scene.override_slot(entity).is_some());
    assert_eq!(
        scene.instance_override_slot(entity),
        scene.override_slot(entity).unwrap()
    );
    cleanup(&mut scene.world);
    assert!(scene.world.resource::<TextureStore>().view(normal).is_err());
}

/// Evict every cached texture nothing draws, as draw collection does.
fn cleanup(world: &mut World) {
    let mut store = world.remove_resource::<MaterialBindGroupStore>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    store.cleanup_stale(
        &HashSet::new(),
        TextureUsers {
            materials: Some(&world.resource::<MaterialStore>()),
            authored: None,
            objects: Some(&world.resource::<ObjectMaterialStore>()),
        },
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    world.insert_resource(store);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
}

#[test]
fn a_texture_that_does_not_resolve_draws_the_materials_own_and_is_reported_once() {
    let Some(mut scene) = scene() else {
        return;
    };
    let own = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&own));
    assert!(acacia_loader::engine::handle_set_loaded(
        &own,
        acacia_image::engine::texture_new(1, 1, ImageFormat::Rgba8, vec![9, 9, 9, 255], Vec::new())
    ));
    let material = scene.material(UnlitMaterial {
        albedo_texture: Some(own.clone()),
        ..UnlitMaterial::default()
    });
    let broken = AssetId::new();
    let _failed = scene
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<Texture>(broken, b"no image");
    let cases = [
        TextureRefParts::Texture(AssetId::new()),
        TextureRefParts::Texture(broken),
        TextureRefParts::RuntimeTexture(0),
        TextureRefParts::RuntimeRenderTexture(0),
        TextureRefParts::RenderTexture(AssetId::new()),
    ];
    let entity = scene.mesh(material);
    for (index, parts) in cases.into_iter().enumerate() {
        scene.set_texture(entity, unlit_material_keys::ALBEDO_TEXTURE, parts);
        scene.frame();
        scene.frame();
        let own_texture = scene
            .world
            .resource::<MaterialBindGroupStore>()
            .cached_base_texture(&own);
        assert_eq!(scene.bound(entity, 0), (own_texture.unwrap(), true), "{parts:?}");
        assert_eq!(scene.reported(entity), index + 1, "{parts:?}");
    }
}

#[test]
fn an_asset_that_is_still_loading_falls_back_without_a_report_until_it_is_there() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(UnlitMaterial::default());
    let entity = scene.mesh(material);
    let image = AssetId::new();
    scene.set_texture(
        entity,
        unlit_material_keys::ALBEDO_TEXTURE,
        TextureRefParts::Texture(image),
    );
    scene.frame();
    assert_eq!(scene.reported(entity), 1);

    // The handle the loader gives while the bytes are on their way.
    let pending = Handle::new(image);
    {
        let mut store = scene.world.resource_mut::<ObjectMaterialStore>();
        let object = store.entries.get_mut(&entity).unwrap();
        object.reported.clear();
        object.textures[0].handle = Some(pending.clone());
    }
    scene.frame();
    assert!(acacia_loader::engine::handle_set_loading(&pending));
    scene.frame();
    assert_eq!(scene.bound(entity, 0), (scene.white(), false));
    assert_eq!(scene.reported(entity), 0);

    assert!(acacia_loader::engine::handle_set_loaded(
        &pending,
        acacia_image::engine::texture_new(1, 1, ImageFormat::Rgba8, vec![9, 9, 9, 255], Vec::new())
    ));
    scene.frame();
    let (texture, ready) = scene.bound(entity, 0);
    assert!(ready && texture != scene.white());
    assert_eq!(scene.reported(entity), 0);
}

#[test]
fn runtime_and_render_textures_bind_what_their_registry_holds_now() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(UnlitMaterial::default());
    let entity = scene.mesh(material);
    let runtime = scene
        .world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(2, 2, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    let render = scene
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let mut groups = Vec::new();
    for parts in [
        TextureRefParts::RuntimeTexture(runtime.value()),
        TextureRefParts::RuntimeRenderTexture(render.value()),
    ] {
        scene.set_texture(entity, unlit_material_keys::ALBEDO_TEXTURE, parts);
        scene.frame();
        let expected = resolve_sampled(&mut scene.world, texture_ref_from_parts(parts), TextureColorSpace::Srgb);
        assert_eq!(scene.bound(entity, 0), (expected.unwrap(), true), "{parts:?}");
        let group = scene.bind_group(entity, material).unwrap();
        scene.frame();
        assert_eq!(scene.bind_group(entity, material), Some(group), "{parts:?}");
        groups.push(group);
    }
    assert_ne!(groups[0], groups[1]);

    let mut targets = scene.world.remove_resource::<RuntimeRenderTextureRegistry>().unwrap();
    assert!(targets.destroy_with_gpu_textures(render, &mut scene.world.resource_mut::<TextureStore>()));
    scene.world.insert_resource(targets);
    scene.frame();
    assert_eq!(scene.bound(entity, 0), (scene.white(), false));
    assert_eq!(scene.reported(entity), 1);
}

#[test]
fn a_runtime_texture_samples_with_its_own_filter_and_wrap_mode() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(UnlitMaterial::default());
    let entity = scene.mesh(material);
    let runtime = scene
        .world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(2, 2, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    let parts = TextureRefParts::RuntimeTexture(runtime.value());
    scene.set_texture(entity, unlit_material_keys::ALBEDO_TEXTURE, parts);
    scene.frame();
    let usual = scene.sampler(entity, 0);

    {
        let mut registry = scene.world.resource_mut::<RuntimeTextureRegistry>();
        let entry = registry.get_mut(runtime).unwrap();
        entry.filter_mode = FilterMode::Nearest;
        entry.wrap_mode = TextureWrapMode::Clamp;
    }
    scene.frame();
    let asked = TextureSampler {
        wrap_u: TextureWrapMode::Clamp,
        wrap_v: TextureWrapMode::Clamp,
        mag: FilterMode::Nearest,
        min: FilterMode::Nearest,
        mip: FilterMode::Nearest,
    };
    let mut samplers = scene.world.remove_resource::<SamplerCache>().unwrap();
    let expected = samplers.get_or_create(
        &scene.world.resource::<GpuDevice>(),
        &acacia_render::engine::texture_sampler_descriptor(&asked),
    );
    scene.world.insert_resource(samplers);
    assert_ne!(usual, expected);
    assert_eq!(scene.sampler(entity, 0), expected);
}

#[test]
fn table_capacity_overflow_falls_back_to_a_per_object_bind_group() {
    let Some(mut scene) = scene() else {
        return;
    };
    let material = scene.material(UnlitMaterial::default());
    let first = scene.mesh(material);
    let second = scene.mesh(material);
    scene.frame();
    scene.set_color(first, unlit_material_keys::BASE_COLOR, [1.0, 0.0, 0.0, 1.0]);
    scene.set_color(second, unlit_material_keys::BASE_COLOR, [0.0, 0.0, 1.0, 1.0]);
    bind_material_overrides(&mut scene.world);

    // 64 bytes fits reserved block 0 (16 B) plus one Unlit uniform block (48 B).
    let mut store = scene.world.remove_resource::<ObjectMaterialStore>().unwrap();
    let mut uniform_table = scene.world.remove_resource::<ObjectUniformTable>().unwrap();
    let mut instance_table = scene.world.remove_resource::<InstanceTable>().unwrap();
    let route_first = prepare::update_single_entity(
        &scene.world,
        first,
        64,
        &mut store,
        Some(&mut uniform_table),
        Some(&mut instance_table),
    );
    let route_second = prepare::update_single_entity(
        &scene.world,
        second,
        64,
        &mut store,
        Some(&mut uniform_table),
        Some(&mut instance_table),
    );
    assert_eq!(route_first, prepare::EntityRoute::Table);
    assert_eq!(route_second, prepare::EntityRoute::Object);
    assert_eq!(uniform_table.slot_of(first), Some(1));
    assert_eq!(uniform_table.slot_of(second), None);
    assert_eq!(instance_table.override_slot_of(first), 1);
    assert_eq!(instance_table.override_slot_of(second), 0);
    assert!(!store.entries.contains_key(&first));
    assert!(store.entries.contains_key(&second));
    scene.world.insert_resource(store);
    scene.world.insert_resource(uniform_table);
    scene.world.insert_resource(instance_table);
}
