use super::*;
use crate::VfxRenderPlugin;
use crate::test_support::components::TestCpuSystem2D;

#[test]
fn registered_views_stage_both_components_on_one_node_in_the_existing_draw_order() {
    let mut app = App::new();
    app.add_plugin(VfxRenderPlugin);
    crate::test_support::components::register_view_2d(&mut app.world);
    crate::test_support::components::register_view(&mut app.world);
    app.world
        .register_component::<TestCpuSystem>("TestCpuSystem");
    app.world
        .register_component::<TestCpuSystem2D>("TestCpuSystem2D");
    let entity = app.world.spawn();
    app.world.add_component(entity, emitter_with_a_particle());

    let effect = CompiledEffect::compile(&crate::test_support::rate_effect(0.0, 10.0));
    let inputs =
        crate::simulate::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100);
    let mut emitter = TestCpuSystem2D::default();
    emitter.emit(1);
    emitter.simulate_compiled(&effect, 0.1, inputs);
    app.world.add_component(entity, emitter);

    let registry = app.world.get_resource::<VfxViewRegistry>().unwrap();
    let mut scratch = VfxInstancePrepScratch::default();
    let mut cache = CompiledEffectCache::default();
    scratch.begin_frame();
    for view in &registry.entries {
        (view.stage)(&app.world, &mut scratch, &mut cache, view);
    }
    let order: Vec<_> = scratch
        .draw_order()
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert_eq!(
        order,
        vec![
            EmitterKey::new(entity, ParticleDimension::D3),
            EmitterKey::new(entity, ParticleDimension::D2),
        ]
    );
    assert_eq!(scratch.live.len(), 2);
    assert_eq!(scratch.existing.len(), 2);
}
