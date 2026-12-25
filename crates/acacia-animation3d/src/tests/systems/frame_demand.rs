fn frame_demand_system() -> (World, impl System) {
    let mut world = World::new();
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<Animator3D>("Animator3D");
    world.insert_resource(FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    ));
    world.insert_resource(AnimationEvaluationCache::default());
    world.insert_resource(AnimationFrameDemandCache::default());

    let mut system = request_animation_frames.into_system();
    system.initialize(&mut world);
    (world, system)
}

#[test]
fn stable_animator_stops_requesting_frames() {
    let (mut world, mut system) = frame_demand_system();
    let entity = world.spawn();
    world.add_component(
        entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(1)),
        },
    );
    world.add_component(
        entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );

    world.resource::<FrameDemand>().take_work();
    system.run(&mut world);
    assert_eq!(
        world.resource::<FrameDemand>().take_work(),
        acacia_app::FrameWork {
            update: true,
            render: true,
            timed: false,
        }
    );

    system.run(&mut world);
    assert_eq!(
        world.resource::<FrameDemand>().take_work(),
        acacia_app::FrameWork {
            update: false,
            render: false,
            timed: false,
        }
    );
}

#[test]
fn animator_parameter_change_requests_a_frame() {
    let (mut world, mut system) = frame_demand_system();
    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("weight".to_owned(), 0);
    acacia_animation_core::engine::parameter_layout_float_defaults_mut(&mut layout).push(0.0);
    let entity = world.spawn();
    world.add_component(
        entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(1)),
        },
    );
    world.add_component(entity, Animator3D::new(AssetId::NIL, 0, &layout));

    world.resource::<FrameDemand>().take_work();
    system.run(&mut world);
    world.resource::<FrameDemand>().take_work();
    world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_float(&acacia_animation_core::engine::animation_float_named("weight"), 1.0);
    system.run(&mut world);

    assert_eq!(
        world.resource::<FrameDemand>().take_work(),
        acacia_app::FrameWork {
            update: true,
            render: true,
            timed: false,
        }
    );
}

#[test]
fn inactive_animator_requests_no_frames_until_it_is_enabled() {
    let (mut world, mut system) = frame_demand_system();
    let entity = world.spawn();
    world.add_component(
        entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(1)),
        },
    );
    world.add_component(
        entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.set_active(entity, false);

    world.resource::<FrameDemand>().take_work();
    system.run(&mut world);
    assert_eq!(
        world.resource::<FrameDemand>().take_work(),
        acacia_app::FrameWork {
            update: false,
            render: false,
            timed: false,
        }
    );

    world.set_active(entity, true);
    system.run(&mut world);
    assert_eq!(
        world.resource::<FrameDemand>().take_work(),
        acacia_app::FrameWork {
            update: true,
            render: true,
            timed: false,
        }
    );
}
