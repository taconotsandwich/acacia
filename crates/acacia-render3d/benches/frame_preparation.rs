use acacia_benchmark_support::criterion_case;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Entity, MaterialPipelineKind, SkinInfluence, SkinInfluences};
use acacia_ecs::{IntoSystem, System, World, WorldTransform3D};
use acacia_gpu::GpuTextureId;
use acacia_loader::{AssetServer, Handle};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::frame_target::{FrameTarget, FrameTargetKind};
use acacia_render::material::MaterialPropertyKind;
use acacia_render3d::engine::{
    MaterialBindingLayouts, apply_set, bind_material_overrides, check_set_uniform, install_material_overrides,
    property_check,
};
use acacia_render3d::systems::sync_referenced_mesh_assets;
use acacia_render3d::{
    BillboardRenderer, Camera3D, CameraLens, Decal, InstanceTable, LodConfig, LodCrossfade, LodIndex, MaterialId,
    MaterialOverrides, MeshFilter, MeshRenderer, MorphTargetDeltas, MorphTargetSet, MorphTargetSource, MorphWeight,
    ProjectionType, SkinnedMeshRenderer, VisibilityBitset3D, frustum_cull_system, install_instance_table,
    lod_bridge_system, lod_select_system, sync_instance_table, unlit_material_keys,
};
use criterion::{Bencher, Criterion, criterion_main};
use glam::{Mat4, Vec3};
use std::hint::black_box;
use std::sync::Arc;

const VERTEX_COUNT: usize = 16_384;
const JOINT_COUNT: usize = 64;
/// One renderable in this many moves each frame, a different one each frame.
const MOVING_EVERY: usize = 100;

/// A world of `count` cubes sharing one mesh and one material, every one in
/// the instance table.
fn static_scene(count: usize) -> (World, Vec<Entity>) {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    install_instance_table(&mut world);
    let mesh = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&mesh);
    acacia_loader::engine::handle_set_loaded(&mesh, cube_mesh());
    let material = MaterialId(AssetId::new());
    let entities = (0..count)
        .map(|index| {
            let entity = world.spawn();
            world.add_component(
                entity,
                acacia_ecs::engine::world_transform_3d(
                    Vec3::new(index as f32, 0.0, 0.0),
                    glam::Quat::IDENTITY,
                    glam::Vec3::ONE,
                ),
            );
            world.add_component(entity, acacia_render3d::engine::mesh_filter_from_handle(mesh.clone()));
            world.add_component(entity, MeshRenderer::default().with_material(material));
            entity
        })
        .collect();
    sync_instance_table(&mut world);
    (world, entities)
}

/// One frame of `count` cubes, one in [`MOVING_EVERY`] of them moving: the
/// records the frame's draws read, brought up to date.
fn mostly_static(bencher: &mut Bencher<'_, acacia_benchmark_support::Instructions>, count: usize) {
    let (mut world, entities) = static_scene(count);
    let mut frame = 0_usize;
    bencher.iter(|| {
        frame += 1;
        for &entity in entities.iter().skip(frame % MOVING_EVERY).step_by(MOVING_EVERY) {
            let mut global = world.get_component_mut::<WorldTransform3D>(entity).unwrap();
            let pos = Vec3::new(global.position().x, frame as f32, global.position().z);
            *global =
                acacia_ecs::engine::world_transform_3d(pos, global.rotation().to_glam(), global.scale().to_glam());
        }
        sync_instance_table(&mut world);
        black_box(world.resource::<InstanceTable>().pending_upload_count());
    });
}

/// One frame in which nothing changes, through the systems that feed the
/// table: `count` cubes with one coarser level, all in view of a camera far
/// enough to select it.
fn unchanged_frame(bencher: &mut Bencher<'_, acacia_benchmark_support::Instructions>, count: usize) {
    let (mut world, entities) = static_scene(count);
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.insert_resource(AssetServer::new());
    world.insert_resource(VisibilityBitset3D::new());
    world.insert_resource(LodConfig::default());
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        1920,
        1080,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    ));
    let level = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&level);
    acacia_loader::engine::handle_set_loaded(&level, cube_mesh());
    for &entity in &entities {
        let mut filter = world.get_component_mut::<MeshFilter>(entity).unwrap();
        acacia_render3d::engine::mesh_filter_set_lod_meshes(&mut filter, vec![level.clone()]);
    }
    let span = count as f32;
    let camera = world.spawn();
    let mut lens = Camera3D::default();
    lens.set_projection_type(ProjectionType::Perspective);
    lens.set_aspect(1.0).unwrap();
    lens.set_lens(
        CameraLens::default()
            .with_field_of_view(std::f32::consts::FRAC_PI_2)
            .with_near_clip(0.1)
            .with_far_clip(span * 4.0),
    )
    .unwrap();
    world.add_component(camera, lens);
    world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(Vec3::new(span * 0.5, 0.0, -span), glam::Quat::IDENTITY, Vec3::ONE),
    );

    let mut resolve = sync_referenced_mesh_assets.into_system();
    let mut cull = frustum_cull_system.into_system();
    let mut bridge = lod_bridge_system.into_system();
    let mut select = lod_select_system.into_system();
    resolve.initialize(&mut world);
    cull.initialize(&mut world);
    bridge.initialize(&mut world);
    select.initialize(&mut world);
    let mut frame = |world: &mut World| {
        resolve.run(world);
        cull.run(world);
        bridge.run(world);
        select.run(world);
        select.flush_commands(world);
        sync_instance_table(world);
    };
    frame(&mut world);
    assert_eq!(
        world.get_component::<LodIndex>(entities[0]).map(|lod| lod.0),
        Some(1),
        "the scene selects its coarser level"
    );
    bencher.iter(|| {
        frame(&mut world);
        black_box(world.resource::<InstanceTable>().pending_upload_count());
    });
}

/// One frame of `count` renderers of one material, `changed` of them setting
/// their base color: the publish of the material's layout and values, and the
/// judging of the sets.
fn material_overrides(bencher: &mut Bencher<'_, acacia_benchmark_support::Instructions>, count: usize, changed: usize) {
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<Decal>("Decal");
    install_material_overrides(&mut world);
    let material = MaterialId(AssetId::new());
    let entities: Vec<Entity> = (0..count)
        .map(|_| {
            let entity = world.spawn();
            world.insert(entity, MeshRenderer::default().with_material(material));
            entity
        })
        .collect();
    let mut frame = 0_u32;
    let (key, kind) = (unlit_material_keys::BASE_COLOR, MaterialPropertyKind::Color);
    let mut run = |world: &mut World| {
        frame = frame.wrapping_add(1);
        world.resource_mut::<MaterialBindingLayouts>().publish_builtin(
            material,
            MaterialPipelineKind::Unlit,
            |_, _| [frame; 4],
        );
        for &entity in &entities[..changed] {
            let property = property_check(&world.resource::<MaterialBindingLayouts>(), material, key, kind)
                .expect("the unlit kind has a base color");
            let overrides = &mut *world.get_component_mut::<MaterialOverrides>(entity).unwrap();
            let color = [(frame % 256) as f32, 0.0, 0.0, 1.0].map(f32::to_bits);
            let write = check_set_uniform(overrides, property, key, kind, color).expect("a finite color");
            apply_set(overrides, write);
        }
        bind_material_overrides(world);
    };
    run(&mut world);
    bencher.iter(|| {
        run(&mut world);
        black_box(world.resource::<MaterialBindingLayouts>().material_count());
    });
}

/// One target moving every vertex along x, with normals along y.
struct SyntheticTarget {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
}

impl MorphTargetSource for SyntheticTarget {
    fn vertex_count(&self) -> u32 {
        VERTEX_COUNT as u32
    }

    fn target_count(&self) -> usize {
        1
    }

    fn target(&self, _index: usize) -> MorphTargetDeltas<'_> {
        MorphTargetDeltas {
            positions: &self.positions,
            normals: &self.normals,
        }
    }
}

fn synthetic_skinning() -> (Vec<Mat4>, SkinInfluences) {
    let matrices = vec![Mat4::IDENTITY; JOINT_COUNT];
    let list = (0..VERTEX_COUNT)
        .map(|index| SkinInfluence {
            joint: (index % JOINT_COUNT) as u16,
            weight: 1.0,
        })
        .collect();
    let influences = SkinInfluences::new(vec![1; VERTEX_COUNT], list).expect("one influence per vertex");
    (matrices, influences)
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before Render3D benchmarks run");
    black_box(samples.workload_seed("sample-3d-minimal").unwrap());
    let (matrices, influences) = synthetic_skinning();
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(matrices.clone().to_script(), influences.clone());

    let mut group = c.benchmark_group("render3d_frame_preparation");
    group.sample_size(10);
    criterion_case!(group, "render3d.skinning.static-inputs.16384", |bencher| {
        bencher.iter(|| {
            renderer.set_skinning(matrices.clone().to_script(), influences.clone());
            black_box(acacia_render3d::engine::skinned_mesh_geometry_revision(&renderer));
        });
    },);
    criterion_case!(group, "render3d.skinning.input-update.16384", |bencher| {
        let mut frame = 0_u32;
        bencher.iter(|| {
            frame = frame.wrapping_add(1);
            let mut animated = matrices.clone();
            animated[1] = Mat4::from_rotation_y(frame as f32 * 0.0001);
            renderer.set_skin_matrices(animated.to_script());
            black_box(acacia_render3d::engine::skinned_mesh_geometry_revision(&renderer));
        });
    },);
    let targets = Arc::new(MorphTargetSet::new(Arc::new(SyntheticTarget {
        positions: vec![[1.0, 0.0, 0.0]; VERTEX_COUNT],
        normals: vec![[0.0, 1.0, 0.0]; VERTEX_COUNT],
    })));
    criterion_case!(group, "render3d.morph.aggregate-update.16384", |bencher| {
        let mut frame = 0_u32;
        bencher.iter(|| {
            frame = frame.wrapping_add(1);
            let amount = (frame as f32 * 0.0001).sin() * 0.01;
            acacia_render3d::engine::skinned_mesh_set_morphs(
                &mut renderer,
                Arc::clone(&targets),
                vec![MorphWeight {
                    target: 0,
                    weight: amount,
                }],
            );
            black_box(acacia_render3d::engine::skinned_mesh_geometry_revision(&renderer));
        });
    },);
    // Indie, AA and AAA scene sizes.
    criterion_case!(group, "render3d.instances.mostly-static.2000", |bencher| {
        mostly_static(bencher, 2_000);
    },);
    criterion_case!(group, "render3d.instances.mostly-static.20000", |bencher| {
        mostly_static(bencher, 20_000);
    },);
    criterion_case!(group, "render3d.instances.mostly-static.200000", |bencher| {
        mostly_static(bencher, 200_000);
    },);
    criterion_case!(group, "render3d.instances.unchanged-frame.20000", |bencher| {
        unchanged_frame(bencher, 20_000);
    },);
    criterion_case!(group, "render3d.material-overrides.unchanged.20000", |bencher| {
        material_overrides(bencher, 20_000, 0);
    },);
    criterion_case!(group, "render3d.material-overrides.changed-200.20000", |bencher| {
        material_overrides(bencher, 20_000, 200);
    },);
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
