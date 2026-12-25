use super::*;
use crate::VfxRenderPlugin;
use crate::render::registry::VfxViewRegistry;
use crate::render::resources::EmitterKey;
use crate::render::scratch::VfxInstancePrepScratch;
use acacia_app::{SortLayer, SortOrder};

#[test]
fn registered_views_stage_both_dimensions_on_one_node_in_draw_order() {
    let mut app = App::new();
    app.add_plugin(VfxRenderPlugin);
    crate::test_support::components::register_view_2d(&mut app.world);
    crate::test_support::components::register_view(&mut app.world);
    let entity = app.world.spawn();
    let effect = compiled(&crate::test_support::rate_effect(0.0, 10.0));
    app.world.insert_resource(GpuDrawList {
        items: vec![
            crate::render_gpu::state::GpuDrawItem {
                id: GpuEmitterId {
                    entity,
                    dimension: ParticleDimension::D3,
                    instance: Default::default(),
                    backend: ParticleBackend::Cpu,
                },
                sub: None,
                effect: Arc::clone(&effect),
                shape: GpuDrawShape::Billboard,
                position: Vec3::ZERO,
                sort_layer: SortLayer::new(0),
                sort_order: SortOrder::new(0),
            },
            crate::render_gpu::state::GpuDrawItem {
                id: GpuEmitterId {
                    entity,
                    dimension: ParticleDimension::D2,
                    instance: Default::default(),
                    backend: ParticleBackend::Gpu,
                },
                sub: None,
                effect,
                shape: GpuDrawShape::Billboard,
                position: Vec3::ZERO,
                sort_layer: SortLayer::new(0),
                sort_order: SortOrder::new(0),
            },
        ],
    });

    let registry = app.world.get_resource::<VfxViewRegistry>().unwrap();
    let mut scratch = VfxInstancePrepScratch::default();
    scratch.begin_frame();
    for view in &registry.entries {
        (view.stage)(&app.world, &mut scratch, view);
    }
    let order: Vec<_> = scratch.draw_order().into_iter().map(|(key, _)| key).collect();
    assert_eq!(
        order,
        vec![
            EmitterKey::new(entity, ParticleDimension::D3),
            EmitterKey::new(entity, ParticleDimension::D2).on_gpu(),
        ]
    );
}

#[test]
fn vfx_view_camera_selects_the_matching_dimension() {
    use crate::render::registry::{VfxViewCamera, VfxViewDescriptor, register_vfx_view, vfx_view_camera};
    use crate::test_support::components::{TestCpuSystem, TestCpuSystem2D, TestGpuSystem, TestGpuSystem2D};

    let descriptor = |pos: Vec3| VfxViewDescriptor {
        camera: match pos.x as i32 {
            3 => |_| VfxViewCamera {
                position: Vec3::new(3.0, 0.0, 0.0),
                facing: Vec3::Z,
                mask: 1,
                depth_view_projection: None,
            },
            _ => |_| VfxViewCamera {
                position: Vec3::new(2.0, 0.0, 0.0),
                facing: Vec3::Z,
                mask: 2,
                depth_view_projection: None,
            },
        },
        uniform: |_| None,
        output_rect: |_, native, _, _| Some(native),
        emitter_position: |_, _| Vec3::ZERO,
        prepare_draw_order: |_| {},
    };

    let mut world = World::new();
    assert!(vfx_view_camera(&world, ParticleDimension::D3).is_none());

    register_vfx_view::<TestCpuSystem, TestGpuSystem>(&mut world, descriptor(Vec3::new(3.0, 0.0, 0.0)));
    assert!(vfx_view_camera(&world, ParticleDimension::D2).is_none());
    let cam_3d = vfx_view_camera(&world, ParticleDimension::D3).expect("3D view registered");
    assert_eq!(cam_3d.position, Vec3::new(3.0, 0.0, 0.0));

    register_vfx_view::<TestCpuSystem2D, TestGpuSystem2D>(&mut world, descriptor(Vec3::new(2.0, 0.0, 0.0)));
    let cam_2d = vfx_view_camera(&world, ParticleDimension::D2).expect("2D view registered");
    let cam_3d = vfx_view_camera(&world, ParticleDimension::D3).expect("3D view still registered");
    assert_eq!(cam_2d.position, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(cam_3d.position, Vec3::new(3.0, 0.0, 0.0));
}
