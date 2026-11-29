use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform3D, RenderLayers};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_material::{DrawLists, MaterialStore, UnlitMaterial};
use acacia_mesh::{BoundingBox, Mesh};
use acacia_render::{FrameTarget, FrameTargetDescriptor, camera::CameraClearMode};
use acacia_render3d::{
    Camera3D, InstanceData, InstanceRange, MaterialId, Projection, StaticInstanceBatch,
    StaticInstanceBatches, StaticInstanceOwner,
};
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::ShaderBackend;
use bytemuck::Zeroable;
use glam::{Mat4, Quat, Vec3};

mod scene;
use scene::*;

#[test]
fn static_batch_draws_every_instance_in_one_draw() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.insert(0.0);
    let modes = [
        (acacia_material::AlphaMode::Opaque, false),
        (acacia_material::AlphaMode::Cutoff(0.5), false),
        (acacia_material::AlphaMode::Opaque, true),
        (acacia_material::AlphaMode::Cutoff(0.5), true),
    ];
    let mut vertex_buffer = None;
    for index in 0..32 {
        let (alpha_mode, double_sided) = modes[index % modes.len()];
        {
            let store = scene.app.world.resource_mut::<MaterialStore>();
            let material = store.get_mut::<UnlitMaterial>(scene.material).unwrap();
            material.alpha_mode = alpha_mode;
            material.double_sided = double_sided;
        }
        let pixels = scene.render(&gpu);
        let lists = scene.app.world.resource::<DrawLists>();
        assert_eq!(
            lists.unlit.len(),
            1,
            "one command draws all three instances"
        );
        if let Some(previous) = vertex_buffer {
            assert_eq!(
                previous, lists.unlit[0].gpu_mesh.vertex_buffer,
                "batch meshes remain resident through cache eviction"
            );
        }
        vertex_buffer = Some(lists.unlit[0].gpu_mesh.vertex_buffer);
        assert_colored_pixels(&pixels, &[16, 48, 80], 0);
        assert_eq!(
            scene
                .app
                .world
                .resource::<StaticInstanceBatches>()
                .pending_upload_count(),
            0
        );
    }
    scene
        .app
        .world
        .resource_mut::<MaterialStore>()
        .get_mut::<UnlitMaterial>(scene.material)
        .unwrap()
        .base_color[3] = 0.25;
    let pixels = scene.render(&gpu);
    assert_eq!(scene.app.world.resource::<DrawLists>().unlit.len(), 1);
    for x in [16, 48, 80] {
        assert_eq!(pixel(&pixels, x), [0, 0, 0, 255]);
    }
}

#[test]
fn culled_batch_issues_no_draw() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.insert(100.0);
    let pixels = scene.render(&gpu);
    assert!(scene.app.world.resource::<DrawLists>().unlit.is_empty());
    assert_eq!(pixel(&pixels, 48), [0, 0, 0, 255]);
    scene.insert(0.0);
    let pixels = scene.render(&gpu);
    assert_eq!(scene.app.world.resource::<DrawLists>().unlit.len(), 1);
    assert!(
        pixel(&pixels, 48)[0] > 64,
        "the same batch draws after moving into view"
    );
    scene
        .app
        .world
        .get_component_mut::<Camera3D>(scene.camera)
        .unwrap()
        .culling_mask = 2;
    let pixels = scene.render(&gpu);
    assert!(scene.app.world.resource::<DrawLists>().unlit.is_empty());
    assert_eq!(pixel(&pixels, 48), [0, 0, 0, 255]);
    assert!(scene.app.world.remove_component::<Camera3D>(scene.camera));
    scene.render(&gpu);
    assert!(scene.app.world.resource::<DrawLists>().unlit.is_empty());
}

#[test]
fn removing_an_uploaded_batch_stops_drawing() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.insert(0.0);
    assert!(pixel(&scene.render(&gpu), 48)[0] > 64);
    let model = scene.app.world.resource::<DrawLists>().unlit[0].model_bind_group;
    assert!(
        scene
            .app
            .world
            .resource_mut::<StaticInstanceBatches>()
            .remove(scene.owner)
    );
    let pixels = scene.render(&gpu);
    assert!(scene.app.world.resource::<DrawLists>().unlit.is_empty());
    assert_eq!(pixel(&pixels, 48), [0, 0, 0, 255]);
    assert!(
        scene
            .app
            .world
            .resource::<acacia_gpu::BindGroupStore>()
            .get_group(model)
            .is_err()
    );
}

#[test]
fn lit_static_batch_draws_every_instance() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene
        .app
        .add_resource(crate::uniform_sky::uniform_sky(&gpu, 0.03));
    scene
        .app
        .world
        .get_component_mut::<Camera3D>(scene.camera)
        .unwrap()
        .exposure
        .ev100 = -4.0;
    scene.app.world.resource_mut::<MaterialStore>().insert(
        scene.material,
        acacia_material::LitMaterial {
            base_color: [0.0, 1.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    scene.insert(0.0);
    for path in [0, 1] {
        scene.path(path);
        let pixels = scene.render(&gpu);
        assert_eq!(scene.app.world.resource::<DrawLists>().lit.len(), 1);
        assert_colored_pixels(&pixels, &[16, 48, 80], 1);
    }
}

#[test]
fn growing_a_static_buffer_rebinds_the_new_instance_records() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.insert(0.0);
    assert_colored_pixels(&scene.render(&gpu), &[16, 48, 80], 0);
    let instances = [100.0, -1.0, 0.0, 1.0, 100.0, 100.0, 100.0, 100.0].map(|x| InstanceData {
        model_matrix: Mat4::from_translation(Vec3::new(x, 0.0, 0.0)).to_cols_array_2d(),
        previous_model_matrix: Mat4::from_translation(Vec3::new(x, 0.0, 0.0)).to_cols_array_2d(),
        entity_index: scene.owner.entity.index(),
        ..InstanceData::zeroed()
    });
    scene
        .app
        .world
        .resource_mut::<StaticInstanceBatches>()
        .insert(
            scene.owner,
            instances.to_vec(),
            vec![StaticInstanceBatch {
                mesh: scene.mesh.clone(),
                material: scene.material,
                range: InstanceRange { first: 1, count: 3 },
                bounds: BoundingBox {
                    min: [-1.5, -0.5, -0.5],
                    max: [1.5, 0.5, 0.5],
                },
                casts_shadows: true,
            }],
        );
    assert_colored_pixels(&scene.render(&gpu), &[32, 48, 64], 0);
}

#[test]
fn unsupported_static_materials_are_skipped_and_can_recover() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.insert(0.0);
    scene.app.world.resource_mut::<MaterialStore>().insert(
        scene.material,
        UnlitMaterial {
            alpha_mode: acacia_material::AlphaMode::Blend,
            ..Default::default()
        },
    );
    let pixels = scene.render(&gpu);
    assert!(scene.app.world.resource::<DrawLists>().unlit.is_empty());
    assert_eq!(pixel(&pixels, 48), [0, 0, 0, 255]);
    scene
        .app
        .world
        .resource_mut::<MaterialStore>()
        .insert(scene.material, acacia_material::StylizedMaterial::default());
    let pixels = scene.render(&gpu);
    assert!(scene.app.world.resource::<DrawLists>().stylized.is_empty());
    assert_eq!(pixel(&pixels, 48), [0, 0, 0, 255]);
    scene.app.world.resource_mut::<MaterialStore>().insert(
        scene.material,
        UnlitMaterial {
            base_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    assert_colored_pixels(&scene.render(&gpu), &[16, 48, 80], 0);
}

#[test]
fn static_batches_coexist_with_a_renderer_on_the_same_owner() {
    use acacia_render3d::{MeshFilter3D, MeshRenderer3D};
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    let material = MaterialId(AssetId::new());
    scene.app.world.resource_mut::<MaterialStore>().insert(
        material,
        UnlitMaterial {
            base_color: [0.0, 0.0, 1.0, 1.0],
            ..Default::default()
        },
    );
    scene
        .app
        .world
        .register_component::<MeshFilter3D>("MeshFilter3D");
    scene
        .app
        .world
        .register_component::<MeshRenderer3D>("MeshRenderer3D");
    scene.app.world.add_component(
        scene.owner.entity,
        MeshFilter3D {
            mesh: scene.mesh.clone(),
            lod_meshes: Vec::new(),
        },
    );
    scene.app.world.add_component(
        scene.owner.entity,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    scene.app.world.add_component(
        scene.owner.entity,
        GlobalTransform3D {
            position: Vec3::X,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    scene.insert(0.0);
    let pixels = scene.render(&gpu);
    assert_colored_pixels(&pixels, &[16, 48, 80], 0);
    assert_colored_pixels(&pixels, &[64], 2);
}

impl Scene {
    fn pbr(&mut self, path: i64, extended: bool) {
        self.app
            .world
            .get_component_mut::<Camera3D>(self.camera)
            .unwrap()
            .exposure
            .ev100 = -4.0;
        self.app.world.resource_mut::<MaterialStore>().insert(
            self.material,
            acacia_material::PbrMaterial {
                base_color: [0.0, 0.0, 0.0, 1.0],
                emissive_color: [1.0, 0.0, 0.0],
                // A specular lobe requires forward rendering; a lone clearcoat
                // can fit in the deferred G-buffer.
                specular: if extended { 0.5 } else { 1.0 },
                lobe_flags: if extended {
                    acacia_material::MATERIAL_FLAG_SPECULAR
                } else {
                    0
                },
                double_sided: true,
                alpha_mode: acacia_material::AlphaMode::Cutoff(0.5),
                ..Default::default()
            },
        );
        self.path(path);
    }
}

#[test]
fn static_batch_fills_the_gbuffer() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.pbr(2, false);
    scene.insert(0.0);
    let pixels = scene.render(&gpu);
    assert_eq!(scene.app.world.resource::<DrawLists>().gbuffer.len(), 1);
    assert!(
        scene
            .app
            .world
            .resource::<acacia_render::RenderPipeline>()
            .feature_info()
            .iter()
            .any(|feature| feature.id == "acacia::gbuffer" && feature.enabled)
    );
    assert_colored_pixels(&pixels, &[16, 48, 80], 0);
}

#[test]
fn static_batch_draws_in_forward_pbr() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    for (path, extended) in [(0, false), (0, true), (1, false), (1, true), (2, true)] {
        scene.pbr(path, extended);
        scene.insert(0.0);
        let pixels = scene.render(&gpu);
        let lists = scene.app.world.resource::<DrawLists>();
        assert_eq!(
            if extended {
                lists.forward_pbr.len()
            } else {
                lists.gbuffer.len()
            },
            1
        );
        assert_colored_pixels(&pixels, &[16, 48, 80], 0);
    }
}

#[test]
fn transmissive_static_batches_are_skipped() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.app.world.resource_mut::<MaterialStore>().insert(
        scene.material,
        acacia_material::PbrMaterial {
            transmission: 1.0,
            lobe_flags: acacia_material::MATERIAL_FLAG_TRANSMISSION,
            ..Default::default()
        },
    );
    scene.insert(0.0);
    let pixels = scene.render(&gpu);
    let lists = scene.app.world.resource::<DrawLists>();
    assert!(
        lists.gbuffer.is_empty() && lists.forward_pbr.is_empty() && lists.transmissive.is_empty()
    );
    assert_eq!(pixel(&pixels, 48), [0, 0, 0, 255]);
}

#[test]
fn static_batch_casts_a_shadow() {
    use acacia_render3d::{MeshFilter3D, MeshRenderer3D};
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.path(2);
    scene
        .app
        .world
        .get_component_mut::<Camera3D>(scene.camera)
        .unwrap()
        .projection = Projection::Perspective {
        fov_y: 2.0 * 0.5_f32.atan(),
        aspect: 1.0,
        near: 0.1,
        far: 20.0,
    };
    *scene
        .app
        .world
        .get_component_mut::<GlobalTransform3D>(scene.camera)
        .unwrap() = GlobalTransform3D {
        position: Vec3::new(0.0, 6.0, 0.0),
        rotation: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)
            * Quat::from_rotation_z(std::f32::consts::PI),
        scale: Vec3::ONE,
    };
    let floor_material = MaterialId(AssetId::new());
    scene
        .app
        .world
        .resource_mut::<MaterialStore>()
        .insert(floor_material, acacia_material::PbrMaterial::default());
    scene
        .app
        .world
        .register_component::<MeshFilter3D>("MeshFilter3D");
    scene
        .app
        .world
        .register_component::<MeshRenderer3D>("MeshRenderer3D");
    let floor = scene.app.world.spawn();
    scene.app.world.add_component(
        floor,
        MeshFilter3D {
            mesh: scene.mesh.clone(),
            lod_meshes: Vec::new(),
        },
    );
    scene.app.world.add_component(
        floor,
        MeshRenderer3D {
            material: floor_material,
            casts_shadows: false,
            ..Default::default()
        },
    );
    scene.app.world.add_component(
        floor,
        GlobalTransform3D {
            position: Vec3::new(0.0, -1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(6.0, 0.1, 6.0),
        },
    );
    scene
        .app
        .world
        .register_component::<acacia_light3d::DirectionalLight3D>("DirectionalLight3D");
    let light = scene.app.world.spawn();
    scene
        .app
        .world
        .add_component(light, acacia_light3d::DirectionalLight3D::default());
    scene.app.world.add_component(
        light,
        GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::from_rotation_arc(Vec3::Z, Vec3::new(1.0, -1.0, 0.4).normalize()),
            scale: Vec3::ONE,
        },
    );
    let instances = [100.0, -2.0].map(|x| InstanceData {
        model_matrix: Mat4::from_translation(Vec3::new(x, 0.0, 0.0)).to_cols_array_2d(),
        previous_model_matrix: Mat4::from_translation(Vec3::new(x, 0.0, 0.0)).to_cols_array_2d(),
        entity_index: scene.owner.entity.index(),
        ..InstanceData::zeroed()
    });
    let [unshadowed, shadowed] = [false, true].map(|casts_shadows| {
        scene
            .app
            .world
            .resource_mut::<StaticInstanceBatches>()
            .insert(
                scene.owner,
                instances.to_vec(),
                vec![StaticInstanceBatch {
                    mesh: scene.mesh.clone(),
                    material: scene.material,
                    range: InstanceRange { first: 1, count: 1 },
                    bounds: BoundingBox {
                        min: [-2.5, -0.5, -0.5],
                        max: [-1.5, 0.5, 0.5],
                    },
                    casts_shadows,
                }],
            );
        scene.render(&gpu)
    });
    assert_colored_pixels(&unshadowed, &[16], 0);
    assert_colored_pixels(&shadowed, &[16], 0);
    let floor_pixel = pixel(&unshadowed, 80);
    assert!(
        floor_pixel[..3].iter().all(|channel| *channel > 64),
        "the floor must be lit before comparing shadows: {floor_pixel:?}"
    );
    let static_casters = scene
        .app
        .world
        .resource::<DrawLists>()
        .unlit
        .iter()
        .filter(|cmd| {
            cmd.casts_shadows
                && cmd
                    .material_passes
                    .contains(acacia_material::MaterialPassMask::SHADOW)
        })
        .count();
    assert_eq!(static_casters, 1);
    scene
        .app
        .world
        .resource_mut::<StaticInstanceBatches>()
        .remove(scene.owner);
    scene
        .app
        .world
        .resource_mut::<acacia_material::GpuDrivenUnlitConfig>()
        .enabled = false;
    let ordinary = scene.app.world.spawn();
    scene.app.world.add_component(
        ordinary,
        MeshFilter3D {
            mesh: scene.mesh.clone(),
            lod_meshes: Vec::new(),
        },
    );
    scene.app.world.add_component(
        ordinary,
        MeshRenderer3D {
            material: scene.material,
            casts_shadows: true,
            ..Default::default()
        },
    );
    scene.app.world.add_component(
        ordinary,
        GlobalTransform3D {
            position: Vec3::new(-2.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    let ordinary_shadowed = scene.render(&gpu);
    let darker_floor_pixels = |image: &[u8]| {
        unshadowed
            .as_chunks::<4>()
            .0
            .iter()
            .zip(image.as_chunks::<4>().0)
            .filter(|(before, after)| {
                before[..3].iter().all(|channel| *channel > 64)
                    && u16::from(before[0]) > u16::from(after[0]) + 24
            })
            .count()
    };
    let ordinary_dark = darker_floor_pixels(&ordinary_shadowed);
    assert!(
        ordinary_dark > 8,
        "ordinary casters must darken the lit floor: {ordinary_dark}"
    );
    let static_dark = darker_floor_pixels(&shadowed);
    assert!(
        static_dark > 8,
        "static casters must darken floor pixels: {static_dark}"
    );
    let overlap = unshadowed
        .as_chunks::<4>()
        .0
        .iter()
        .zip(shadowed.as_chunks::<4>().0)
        .zip(ordinary_shadowed.as_chunks::<4>().0)
        .filter(|((before, batch), ordinary)| {
            before[..3].iter().all(|channel| *channel > 64)
                && u16::from(before[0]) > u16::from(batch[0]) + 24
                && u16::from(before[0]) > u16::from(ordinary[0]) + 24
        })
        .count();
    assert!(
        overlap * 10 >= static_dark * 9 && overlap * 10 >= ordinary_dark * 9,
        "static and ordinary casters at the same world transform must have the same shadow footprint"
    );
}
