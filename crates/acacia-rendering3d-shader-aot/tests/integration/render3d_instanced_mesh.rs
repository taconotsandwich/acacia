//! End-to-end GPU pixel tests for [`InstancedMeshRenderer`]: drawing multiple
//! instances from one component in `Local` and `World` space, pooling via
//! `visible_count` without reallocating `InstanceTable` slots, rendering
//! `RuntimeMesh` instances (including in-place updates and drop), and drawing
//! with `StylizedMaterial` and authored opaque `MaterialInstance` materials.

use acacia_core::engine::{ToScript, script_slice};
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::{MeshRefParts, mesh_ref_from_parts};
use acacia_core::{AssetId, AssetRef, Color, CompareFunction, FrontFace};
use acacia_light3d::DirectionalLight3D;
use acacia_loader::Handle;
use acacia_material::{
    AuthoredMaterialAsset, AuthoredMaterialStore, DrawLists, MaterialStore, StylizedMaterial, UnlitMaterial,
};
use acacia_mesh::{Mesh, cube_mesh};
use acacia_render::material::{
    MATERIAL_SHADER_SCHEMA, MaterialBlendMode, MaterialCullMode, MaterialPass, MaterialPassTag, MaterialShader,
    MaterialShaderRender,
};
use acacia_render3d::engine::instanced_mesh_renderer_from_handle;
use acacia_render3d::{InstanceSpace, InstancedMeshRenderer, MaterialId, MeshData, RuntimeMeshRegistry};
use acacia_shader::{ShaderVariantSet, VariantKey};
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::scene_fixture::{Pixel, composed_mixed_app, look_orthographically, pixel, render};

fn loaded_cube() -> Handle<Mesh> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, cube_mesh());
    handle
}

fn tile_mat(x: f32) -> Mat4 {
    Mat4::from_scale_rotation_translation(Vec3::new(8.0, 8.0, 1.0), Quat::IDENTITY, Vec3::new(x, 0.0, 0.0))
}

#[test]
fn instanced_mesh_draws_local_world_visible_count_and_clear() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(&gpu, false, &[], false, 1);
    look_orthographically(&mut app, camera);

    let mat_id = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(mat_id, UnlitMaterial::default().with_base_color(Color::GREEN));

    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(16.0, 0.0, 0.0), Quat::IDENTITY, Vec3::ONE),
    );
    let mut renderer = instanced_mesh_renderer_from_handle(loaded_cube())
        .with_material(mat_id)
        .unwrap()
        .with_space(InstanceSpace::Local)
        .with_sort_layer(SortLayer::new(2))
        .with_sort_order(SortOrder::new(5));
    // Owner at +16; local x = -32, -16, 0 -> world x = -16 (px 16), 0 (px 32), +16 (px 48).
    renderer
        .set_transforms(&[
            tile_mat(-32.0).to_script(),
            tile_mat(-16.0).to_script(),
            tile_mat(0.0).to_script(),
        ])
        .unwrap();
    app.world.add_component(entity, renderer);

    let frame1 = render(&mut app, &target, &gpu);
    let first_range = {
        let lists = app.world.resource::<DrawLists>();
        assert_eq!(lists.unlit.len(), 1, "one instanced draw command draws all 3 copies");
        let range = lists.unlit[0].instances.expect("instanced draw carries range");
        assert_eq!(range.count, 3);
        range
    };
    for x in [16, 32, 48] {
        assert!(
            Pixel::Greenish.matches(pixel(&frame1, x)),
            "expected green instance at x={x}, got {:?}",
            pixel(&frame1, x)
        );
    }

    // Shrink visible_count to 2 -> drops rightmost copy while keeping the exact same table range.
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_visible_count(2)
        .unwrap();
    let frame2 = render(&mut app, &target, &gpu);
    {
        let lists = app.world.resource::<DrawLists>();
        let range = lists.unlit[0].instances.expect("instanced draw carries range");
        assert_eq!(range.first, first_range.first, "visible_count keeps the table range");
        assert_eq!(range.count, 2);
    }
    assert!(Pixel::Greenish.matches(pixel(&frame2, 16)));
    assert!(Pixel::Greenish.matches(pixel(&frame2, 32)));
    assert!(
        Pixel::Reddish.matches(pixel(&frame2, 48)),
        "hidden 3rd instance must leave clear red at x=48, got {:?}",
        pixel(&frame2, 48)
    );

    // Switch to World space: local offsets (-16, 0) now apply directly without the +16 owner offset.
    {
        let mut comp = app.world.get_component_mut::<InstancedMeshRenderer>(entity).unwrap();
        comp.set_space(InstanceSpace::World);
        comp.set_transforms(&[tile_mat(16.0).to_script()]).unwrap();
    }
    let frame3 = render(&mut app, &target, &gpu);
    assert!(Pixel::Reddish.matches(pixel(&frame3, 16)));
    assert!(Pixel::Reddish.matches(pixel(&frame3, 32)));
    assert!(
        Pixel::Greenish.matches(pixel(&frame3, 48)),
        "World space instance at x=+16 must draw at px 48 regardless of owner transform, got {:?}",
        pixel(&frame3, 48)
    );

    // Clear removes all instances cleanly.
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .clear();
    let frame4 = render(&mut app, &target, &gpu);
    assert!(app.world.resource::<DrawLists>().unlit.is_empty());
    assert!(Pixel::Reddish.matches(pixel(&frame4, 48)));
}

#[test]
fn instanced_mesh_with_runtime_mesh_draws_updates_and_stops_after_drop() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(&gpu, false, &[], false, 1);
    look_orthographically(&mut app, camera);

    let mat_id = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(mat_id, UnlitMaterial::default().with_base_color(Color::WHITE));

    let positions = [
        Vec3::new(-4.0, -4.0, 0.0),
        Vec3::new(4.0, -4.0, 0.0),
        Vec3::new(4.0, 4.0, 0.0),
        Vec3::new(-4.0, 4.0, 0.0),
    ];
    let indices = [0u32, 1, 2, 0, 2, 3];
    let normals = MeshData::generate_normals(script_slice(&positions), &indices).unwrap();
    let uvs = [
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(0.0, 1.0),
    ];

    let handle = app
        .world
        .resource_mut::<RuntimeMeshRegistry>()
        .create(&MeshData {
            positions: script_slice(&positions),
            indices: &indices,
            normals: &normals,
            uvs: script_slice(&uvs),
            colors: &[Color::GREEN; 4],
            tangents: &[],
        })
        .unwrap();

    let entity = app.world.spawn();
    let mut renderer = InstancedMeshRenderer::default()
        .with_mesh(mesh_ref_from_parts(MeshRefParts::Runtime(handle.value())))
        .with_material(mat_id)
        .unwrap()
        .with_space(InstanceSpace::World);
    renderer
        .set_transforms(&[
            Mat4::from_translation(Vec3::new(-16.0, 0.0, 0.0)).to_script(),
            Mat4::from_translation(Vec3::new(16.0, 0.0, 0.0)).to_script(),
        ])
        .unwrap();
    app.world.add_component(entity, renderer);

    let frame1 = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Greenish.matches(pixel(&frame1, 16)),
        "RuntimeMesh left instance must draw green, got {:?}",
        pixel(&frame1, 16)
    );
    assert!(
        Pixel::Greenish.matches(pixel(&frame1, 48)),
        "RuntimeMesh right instance must draw green, got {:?}",
        pixel(&frame1, 48)
    );

    // Update the RuntimeMesh colors to blue in place; both instances pick it up.
    app.world
        .resource_mut::<RuntimeMeshRegistry>()
        .update(
            handle,
            &MeshData {
                positions: script_slice(&positions),
                indices: &indices,
                normals: &normals,
                uvs: script_slice(&uvs),
                colors: &[Color::BLUE; 4],
                tangents: &[],
            },
        )
        .unwrap();
    let frame2 = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Bluish.matches(pixel(&frame2, 16)),
        "updated RuntimeMesh left instance must draw blue, got {:?}",
        pixel(&frame2, 16)
    );
    assert!(
        Pixel::Bluish.matches(pixel(&frame2, 48)),
        "updated RuntimeMesh right instance must draw blue, got {:?}",
        pixel(&frame2, 48)
    );

    // Dropping the RuntimeMesh removes the batch after PostRender release.
    app.world
        .resource::<RuntimeMeshRegistry>()
        .dropped_handles()
        .push(handle);
    let _ = render(&mut app, &target, &gpu);
    let frame3 = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Reddish.matches(pixel(&frame3, 16)),
        "dropped RuntimeMesh must stop drawing, got {:?}",
        pixel(&frame3, 16)
    );
    assert!(Pixel::Reddish.matches(pixel(&frame3, 48)));
}

#[test]
fn instanced_mesh_draws_with_stylized_material() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(&gpu, false, &[], false, 1);
    look_orthographically(&mut app, camera);

    // Light facing the quads (+Z surface normal lit from +Z -> light direction -Z).
    let light = app.world.spawn();
    app.world.add_component(
        light,
        DirectionalLight3D::default()
            .with_color(Color::WHITE)
            .unwrap()
            .with_intensity(3.0)
            .unwrap(),
    );
    app.world.add_component(
        light,
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
    );

    let mat_id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        mat_id,
        StylizedMaterial::default()
            .with_base_color(Color::new(0.0, 0.9, 0.0, 1.0))
            .with_shade_color(Color::new(0.0, 0.7, 0.0, 1.0)),
    );

    let entity = app.world.spawn();
    let mut renderer = instanced_mesh_renderer_from_handle(loaded_cube())
        .with_material(mat_id)
        .unwrap()
        .with_space(InstanceSpace::World);
    renderer
        .set_transforms(&[tile_mat(-16.0).to_script(), tile_mat(16.0).to_script()])
        .unwrap();
    app.world.add_component(entity, renderer);

    let frame = render(&mut app, &target, &gpu);
    assert_eq!(
        app.world.resource::<DrawLists>().stylized.len(),
        1,
        "StylizedMaterial instanced batch must emit one stylized draw command"
    );
    assert!(
        Pixel::Greenish.matches(pixel(&frame, 16)),
        "StylizedMaterial left instance must draw green, got {:?}",
        pixel(&frame, 16)
    );
    assert!(
        Pixel::Greenish.matches(pixel(&frame, 48)),
        "StylizedMaterial right instance must draw green, got {:?}",
        pixel(&frame, 48)
    );
}

const INSTANCED_AUTHORED_WGSL: &str = r#"#import "../common/uniforms.wgsl"
#import "../common/instance.wgsl"

@group(2) @binding(1) var<storage, read> instances: array<InstanceData>;

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @builtin(instance_index) instance_index: u32,
) -> @builtin(position) vec4<f32> {
    let model = instances[instance_index].model_matrix;
    return camera.view_proj * (model * vec4<f32>(position, 1.0));
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.85, 0.0, 1.0);
}
"#;

const INSTANCED_AUTHORED_VARIANT_SET: ShaderVariantSet = ShaderVariantSet {
    name: "test_instanced_authored_surface",
    root_path: "shaders/tests/instanced_authored.wgsl",
    root_source: INSTANCED_AUTHORED_WGSL,
    includes: acacia_material::shader_registry::OBJECT_MOTION.includes,
    define_sets: &[&[]],
};

fn authored_opaque_material() -> AuthoredMaterialAsset {
    let shader_id = AssetId::new();
    let pass = MaterialPass {
        name: "opaque".to_string(),
        tag: MaterialPassTag::OPAQUE,
        vertex_entry: "vs_main".to_string(),
        fragment_entry: Some("fs_main".to_string()),
        cull: MaterialCullMode::Back,
        front_face: FrontFace::Ccw,
        depth_compare: CompareFunction::LessEqual,
        depth_write: true,
        blend: MaterialBlendMode::Opaque,
    };
    let shader = Arc::new(MaterialShader {
        schema: MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::new(shader_id),
        abi_digest: [0; 32],
        interface_digest: [0; 32],
        descriptor_digest: [9; 32],
        uniform_size: 0,
        uniform_visibility: acacia_rhi::ShaderStages::empty(),
        properties: Vec::new(),
        samplers: Vec::new(),
        render: MaterialShaderRender::Passes { passes: vec![pass] },
    });
    let instance = Arc::new(acacia_render::engine::material_instance_from_data(
        acacia_render::engine::MaterialInstanceData {
            shader: AssetRef::new(shader_id),
            shader_descriptor_digest: [9; 32],
            value_digest: [10; 32],
            uniform_words: Vec::new(),
            textures: Vec::new(),
            surface: None,
        },
    ));
    AuthoredMaterialAsset::new(
        instance,
        shader,
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "test_instanced_authored_surface",
            BTreeSet::new(),
        ))),
        Vec::new(),
    )
}

#[test]
fn instanced_mesh_draws_with_authored_opaque_material() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(
        &gpu,
        false,
        &[("test_instanced_authored", &[INSTANCED_AUTHORED_VARIANT_SET])],
        false,
        1,
    );
    look_orthographically(&mut app, camera);

    app.world.remove_resource::<acacia_loader::AssetServer>();
    let mat_id = MaterialId(AssetId::new());
    app.world
        .resource_mut::<AuthoredMaterialStore>()
        .insert(mat_id, authored_opaque_material());

    let entity = app.world.spawn();
    let mut renderer = instanced_mesh_renderer_from_handle(loaded_cube())
        .with_material(mat_id)
        .unwrap()
        .with_space(InstanceSpace::World);
    renderer
        .set_transforms(&[tile_mat(-16.0).to_script(), tile_mat(16.0).to_script()])
        .unwrap();
    app.world.add_component(entity, renderer);

    let bytes = render(&mut app, &target, &gpu);
    assert_eq!(
        app.world.resource::<DrawLists>().authored_opaque.len(),
        1,
        "authored opaque instanced batch must emit one AuthoredDrawCommand"
    );
    let left = pixel(&bytes, 16);
    let center = pixel(&bytes, 32);
    let right = pixel(&bytes, 48);
    assert!(
        Pixel::Greenish.matches(left),
        "authored opaque left instance must draw green, got {left:?}"
    );
    assert!(
        Pixel::Reddish.matches(center),
        "authored opaque gap at center must stay red, got {center:?}"
    );
    assert!(
        Pixel::Greenish.matches(right),
        "authored opaque right instance must draw green, got {right:?}"
    );
}

#[test]
fn instanced_mesh_authored_material_emits_opaque_and_custom_pass_and_skips_transparent() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(
        &gpu,
        false,
        &[("test_instanced_authored", &[INSTANCED_AUTHORED_VARIANT_SET])],
        false,
        1,
    );
    look_orthographically(&mut app, camera);

    app.world.remove_resource::<acacia_loader::AssetServer>();
    let shader_id = AssetId::new();
    let outline_tag = MaterialPassTag::new("outline");
    let make_pass = |name: &str, tag: MaterialPassTag, blend: MaterialBlendMode, depth_write: bool| MaterialPass {
        name: name.to_string(),
        tag,
        vertex_entry: "vs_main".to_string(),
        fragment_entry: Some("fs_main".to_string()),
        cull: MaterialCullMode::Back,
        front_face: FrontFace::Ccw,
        depth_compare: CompareFunction::LessEqual,
        depth_write,
        blend,
    };
    let shader = Arc::new(MaterialShader {
        schema: MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::new(shader_id),
        abi_digest: [0; 32],
        interface_digest: [0; 32],
        descriptor_digest: [11; 32],
        uniform_size: 0,
        uniform_visibility: acacia_rhi::ShaderStages::empty(),
        properties: Vec::new(),
        samplers: Vec::new(),
        render: MaterialShaderRender::Passes {
            passes: vec![
                make_pass("opaque", MaterialPassTag::OPAQUE, MaterialBlendMode::Opaque, true),
                make_pass("outline", outline_tag.clone(), MaterialBlendMode::Opaque, true),
                make_pass(
                    "transparent",
                    MaterialPassTag::TRANSPARENT,
                    MaterialBlendMode::Alpha,
                    false,
                ),
            ],
        },
    });
    let instance = Arc::new(acacia_render::engine::material_instance_from_data(
        acacia_render::engine::MaterialInstanceData {
            shader: AssetRef::new(shader_id),
            shader_descriptor_digest: [11; 32],
            value_digest: [12; 32],
            uniform_words: Vec::new(),
            textures: Vec::new(),
            surface: None,
        },
    ));
    let asset = AuthoredMaterialAsset::new(
        instance,
        shader,
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "test_instanced_authored_surface",
            BTreeSet::new(),
        ))),
        Vec::new(),
    );
    let mat_id = MaterialId(AssetId::new());
    app.world.resource_mut::<AuthoredMaterialStore>().insert(mat_id, asset);

    let entity = app.world.spawn();
    let mut renderer = instanced_mesh_renderer_from_handle(loaded_cube())
        .with_material(mat_id)
        .unwrap()
        .with_space(InstanceSpace::World);
    renderer
        .set_transforms(&[tile_mat(-16.0).to_script(), tile_mat(16.0).to_script()])
        .unwrap();
    app.world.add_component(entity, renderer);

    let _bytes = render(&mut app, &target, &gpu);
    let expected_range = app
        .world
        .resource::<acacia_render3d::StaticInstanceBatches>()
        .draws()
        .next()
        .expect("uploaded batch")
        .instances();
    let lists = app.world.resource::<DrawLists>();
    assert_eq!(lists.authored_opaque.len(), 1, "opaque pass must be emitted");
    assert_eq!(lists.authored_opaque[0].instances, Some(expected_range));
    assert_eq!(
        lists.authored_custom.len(),
        1,
        "custom pass on authored instanced material must be emitted"
    );
    assert_eq!(lists.authored_custom[0].tag, outline_tag);
    assert_eq!(lists.authored_custom[0].instances, Some(expected_range));
    assert!(
        lists.authored_transparent.is_empty(),
        "transparent pass must be skipped on static instance batches"
    );
}
