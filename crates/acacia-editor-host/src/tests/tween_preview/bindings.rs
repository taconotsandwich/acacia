use super::*;
use acacia_tween::{TweenClip, TweenPreview};

#[test]
fn registered_component_bindings_use_typed_native_access_and_restore() {
    struct Color {
        value: Vec4,
    }
    acacia_ecs::impl_component!(Color);
    let mut world = World::new();
    world.register_component::<Color>("Color");
    let entity = world.spawn();
    world.add_component(entity, Color { value: Vec4::ONE });
    TweenBinding::<Vec4>::register_native::<Color>(
        &mut world,
        "value",
        0,
        |c| c.value,
        |c, v| c.value = v,
    )
    .unwrap();
    let binding = TweenPreviewBinding {
        name: "color".into(),
        node_id: "node".into(),
        target: TweenPreviewTarget::Component {
            component: "Color".into(),
            field: "value".into(),
            kind: TweenValueKind::Vector4,
        },
    };
    let bindings =
        resolve_bindings(&world, std::slice::from_ref(&binding), |_| Some(entity)).unwrap();
    let clip = TweenClip::to(
        TweenTarget::<Vec4>::named("color").unwrap(),
        Vec4::ZERO,
        1.,
        Default::default(),
    )
    .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &bindings).unwrap();
        preview.seek(0.5).unwrap();
        assert_eq!(
            preview
                .world()
                .get_component::<Color>(entity)
                .unwrap()
                .value,
            Vec4::splat(0.5)
        );
    }
    assert_eq!(
        world.get_component::<Color>(entity).unwrap().value,
        Vec4::ONE
    );
    assert!(
        resolve_bindings(&world, &[binding.clone(), binding.clone()], |_| Some(
            entity
        ))
        .is_err()
    );
    assert!(resolve_bindings(&world, std::slice::from_ref(&binding), |_| None).is_err());
    let bad = TweenPreviewBinding {
        target: TweenPreviewTarget::Component {
            component: "Color".into(),
            field: "value".into(),
            kind: TweenValueKind::Quaternion,
        },
        ..binding
    };
    assert!(resolve_bindings(&world, &[bad], |_| Some(entity)).is_err());
}
