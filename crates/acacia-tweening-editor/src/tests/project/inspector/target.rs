use super::*;
use acacia_tween::{TweenBindings, TweenClip, TweenClock, TweenPlugin, TweenSettings, TweenTarget};

#[test]
fn scalar_axis_authoring_changes_only_the_selected_native_channel() {
    let clip = TweenClip::to(
        TweenTarget::<f32>::named("scale").unwrap(),
        10.,
        1.,
        TweenSettings {
            clock: TweenClock::Manual,
            ..Default::default()
        },
    )
    .unwrap();
    let mut doc = TweenDocument::read(&acacia_tween::engine::clip_serialize(&clip).unwrap()).unwrap();
    super::super::edit::apply(&mut doc, "tween:0:@binding-type", "Vector3").unwrap();
    super::super::edit::apply(&mut doc, "tween:0:@channels", "Y").unwrap();
    doc.encode().unwrap();
    let values = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let recorded = values.clone();
    let target = acacia_tween::engine::target_output(acacia_core::Vector3::new(1., 2., 3.), move |_, value| {
        recorded.lock().unwrap().push(value)
    })
    .unwrap();
    let mut bindings = TweenBindings::new();
    bindings.bind_target("scale", target).unwrap();
    let mut world = acacia_ecs::World::new();
    let handle = acacia_tween::engine::clip_play_with(&doc.clip().unwrap(), &mut world, &bindings).unwrap();
    TweenPlugin::advance_manual(&mut world, 1.).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(*values.lock().unwrap(), [acacia_core::Vector3::new(1., 10., 3.)]);
    super::super::edit::apply(&mut doc, "tween:0:@channels", "All (uniform)").unwrap();
    doc.encode().unwrap();
    super::super::edit::apply(&mut doc, "tween:0:@binding-type", "Float").unwrap();
    assert_eq!(doc.nodes()[0]["target"], json!({"name":"scale"}));
}
