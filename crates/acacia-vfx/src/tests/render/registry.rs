use super::*;
use crate::VfxRenderPlugin;
use crate::render::registry::VfxViewRegistry;
use crate::render::resources::EmitterKey;
use crate::render::scratch::VfxInstancePrepScratch;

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
                sorting_order: 0,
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
                sorting_order: 0,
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
