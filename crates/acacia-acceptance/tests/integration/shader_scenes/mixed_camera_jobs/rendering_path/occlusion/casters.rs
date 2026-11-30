use super::*;

#[derive(Clone, Copy, Debug)]
enum Caster {
    None,
    Opaque,
    Forward,
    Transmissive,
    Blended,
    Disabled,
    Authored,
    Static,
}

fn add_caster(app: &mut acacia_app::App, kind: Caster) {
    use acacia_material::{AlphaMode, Clearcoat, PbrMaterial, Sheen};
    use acacia_render3d::{
        InstanceData, InstanceRange, StaticInstanceBatch, StaticInstanceBatches,
        StaticInstanceOwner,
    };
    use bytemuck::Zeroable;
    let position = FACE + Vec3::new(-4.0, 0.0, 4.0);
    if matches!(kind, Caster::None) {
        return;
    }
    if matches!(kind, Caster::Authored) {
        let entity = super::super::super::target_settings::project_material_box(app);
        *app.world
            .get_component_mut::<GlobalTransform3D>(entity)
            .unwrap() = GlobalTransform3D {
            position,
            scale: Vec3::splat(4.0),
            ..Default::default()
        };
        return;
    }
    let mut material = white();
    match kind {
        Caster::Forward => {
            material.set_clearcoat(Clearcoat {
                factor: 1.0,
                ..Default::default()
            });
            material.set_sheen(Sheen {
                color: [1.0; 3],
                ..Default::default()
            });
            assert_eq!(
                material.shading_path(),
                acacia_material::ShadingPath::ForwardOpaque
            );
        }
        Caster::Transmissive => {
            material = PbrMaterial {
                transmission: 1.0,
                lobe_flags: acacia_material::MATERIAL_FLAG_TRANSMISSION,
                ..material
            };
        }
        Caster::Blended => material.alpha_mode = AlphaMode::Blend,
        _ => {}
    }
    let id = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(id, material);
    let entity = app.world.spawn();
    let transform = GlobalTransform3D {
        position,
        scale: Vec3::splat(4.0),
        ..Default::default()
    };
    if matches!(kind, Caster::Static) {
        let model = glam::Mat4::from_scale_rotation_translation(
            transform.scale,
            transform.rotation,
            position,
        );
        app.world.resource_mut::<StaticInstanceBatches>().insert(
            StaticInstanceOwner { entity, key: 0 },
            vec![
                InstanceData {
                    model_matrix: glam::Mat4::from_translation(Vec3::splat(1000.0))
                        .to_cols_array_2d(),
                    ..InstanceData::zeroed()
                },
                InstanceData {
                    model_matrix: model.to_cols_array_2d(),
                    ..InstanceData::zeroed()
                },
            ],
            vec![StaticInstanceBatch {
                mesh: loaded(cube_mesh()),
                material: id,
                range: InstanceRange { first: 1, count: 1 },
                bounds: acacia_mesh::BoundingBox {
                    min: (position - Vec3::splat(2.0)).to_array(),
                    max: (position + Vec3::splat(2.0)).to_array(),
                },
                casts_shadows: true,
            }],
        );
    } else {
        app.world.add_component(
            entity,
            MeshFilter3D {
                mesh: loaded(cube_mesh()),
                lod_meshes: Vec::new(),
            },
        );
        app.world.add_component(
            entity,
            MeshRenderer3D {
                material: id,
                casts_shadows: !matches!(kind, Caster::Disabled),
                ..Default::default()
            },
        );
        app.world.add_component(entity, transform);
    }
}

fn secondary_shadow_pixel(
    gpu: &GpuDevice,
    samples: u32,
    scale: f32,
    extra: Extra,
    caster: Caster,
    spot: bool,
    layered: bool,
) -> [u8; 4] {
    let (mut app, target, secondary, _) = world_space_app(gpu, samples, white(), extra);
    app.world
        .resource_mut::<acacia_render::RenderTargetSettings>()
        .render_scale = scale;
    app.world
        .get_component_mut::<Camera3D>(secondary)
        .unwrap()
        .exposure
        .ev100 = 0.0;
    *app.world
        .get_component_mut::<GlobalTransform3D>(secondary)
        .unwrap() = GlobalTransform3D {
        position: FACE + 120.0 * Vec3::Z,
        rotation: Quat::from_rotation_y(PI),
        scale: Vec3::ONE,
    };
    local_shadow_scene(&mut app, spot, false, layered, 0.0);
    add_caster(&mut app, caster);
    let primary = app.world.spawn();
    app.world.add_component(
        primary,
        Camera3D {
            priority: 10,
            viewport: acacia_render::camera::CameraViewport {
                x: 0.0,
                y: 0.0,
                width: 0.125,
                height: 0.125,
            },
            ..Default::default()
        },
    );
    app.world.add_component(
        primary,
        GlobalTransform3D {
            position: Vec3::splat(1000.0),
            ..Default::default()
        },
    );
    let pixels = render(&mut app, &target, gpu);
    let visible = app.world.resource::<acacia_material::DrawLists>();
    assert!(
        visible.gbuffer.is_empty()
            && visible.forward_pbr.is_empty()
            && visible.transmissive.is_empty()
            && visible.authored_opaque.is_empty()
            && visible.transparent.is_empty(),
        "primary camera must retain its own empty visible draw lists"
    );
    pixel(&pixels, super::super::super::SIZE / 2)
}

#[test]
fn local_shadows_include_casters_outside_the_primary_view() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        for scale in [1.0, 0.5] {
            for extra in [NO_EXTRA, FORWARD] {
                for spot in [false, true] {
                    for layered in [false, true] {
                        let lit = secondary_shadow_pixel(
                            &gpu,
                            samples,
                            scale,
                            extra,
                            Caster::None,
                            spot,
                            layered,
                        );
                        let shadowed = secondary_shadow_pixel(
                            &gpu,
                            samples,
                            scale,
                            extra,
                            Caster::Opaque,
                            spot,
                            layered,
                        );
                        assert!(
                            lit[1] >= shadowed[1].saturating_add(64),
                            "samples={samples} scale={scale} spot={spot} layered={layered}: secondary output lit={lit:?}, shadowed={shadowed:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn shadow_collection_preserves_each_material_casting_policy() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let lit = secondary_shadow_pixel(&gpu, 1, 1.0, NO_EXTRA, Caster::None, true, true);
    for caster in [Caster::Forward, Caster::Transmissive, Caster::Static] {
        let shadowed = secondary_shadow_pixel(&gpu, 1, 1.0, NO_EXTRA, caster, true, true);
        assert!(
            lit[1] >= shadowed[1].saturating_add(64),
            "{caster:?}: lit={lit:?}, shadowed={shadowed:?}"
        );
    }
    for caster in [Caster::Blended, Caster::Disabled, Caster::Authored] {
        let unshadowed = secondary_shadow_pixel(&gpu, 1, 1.0, NO_EXTRA, caster, true, true);
        assert!(
            near(lit, unshadowed, 4),
            "{caster:?}: lit={lit:?}, unshadowed={unshadowed:?}"
        );
    }
}

#[test]
fn directional_shadows_include_casters_behind_the_camera() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for layered in [false, true] {
        let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
        *app.world
            .get_component_mut::<GlobalTransform3D>(camera)
            .unwrap() = GlobalTransform3D {
            position: FACE + 4.0 * Vec3::Z,
            rotation: Quat::from_rotation_y(PI),
            scale: Vec3::ONE,
        };
        app.world
            .get_component_mut::<Camera3D>(camera)
            .unwrap()
            .exposure
            .ev100 = 0.0;
        app.world
            .resource_mut::<acacia_light3d::shadow::ShadowConfig>()
            .max_distance = 60.0;
        if layered {
            app.world
                .insert_resource(acacia_render::MultiviewSupport(0));
        }
        super::super::sun(&mut app);
        let lit = pixel(
            &render(&mut app, &target, &gpu),
            super::super::super::SIZE / 2,
        );
        super::super::shadow_occluder(&mut app, FACE + Vec3::new(-20.0, 0.0, 20.0), 8.0);
        let shadowed = pixel(
            &render(&mut app, &target, &gpu),
            super::super::super::SIZE / 2,
        );
        assert!(
            lit[1] >= shadowed[1].saturating_add(64),
            "layered={layered}: lit={lit:?}, shadowed={shadowed:?}"
        );
        let mut caster = None;
        app.world.query_each::<(acacia_core::Entity, &GlobalTransform3D, &MeshRenderer3D), acacia_ecs::Active, ()>(
            |(entity, transform, _)| {
                if transform.position.z > FACE.z + 10.0 { caster = Some(entity); }
            },
        );
        let caster = caster.expect("off-camera caster exists");
        assert!(
            !app.world
                .resource::<acacia_render3d::VisibilityBitset3D>()
                .test(caster.index())
        );
        app.world
            .get_component_mut::<MeshRenderer3D>(caster)
            .unwrap()
            .casts_shadows = false;
        let unshadowed = pixel(
            &render(&mut app, &target, &gpu),
            super::super::super::SIZE / 2,
        );
        assert!(
            near(lit, unshadowed, 4),
            "clearing the frame caster list removes disabled casters"
        );
    }
}

#[test]
fn static_casters_outside_the_primary_view_reach_every_local_map_path() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for spot in [false, true] {
        for layered in [false, true] {
            let lit = secondary_shadow_pixel(&gpu, 4, 0.5, FORWARD, Caster::None, spot, layered);
            let shadowed =
                secondary_shadow_pixel(&gpu, 4, 0.5, FORWARD, Caster::Static, spot, layered);
            assert!(
                lit[1] >= shadowed[1].saturating_add(64),
                "spot={spot} layered={layered}: static lit={lit:?}, shadowed={shadowed:?}"
            );
        }
    }
}
