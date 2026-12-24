#[test]
fn device_platform_user_reads_the_provider_value_and_zero_for_none() {
    let mut world = setup_world_with_input();
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .set_provider(Box::new(
            acacia_input::provider::MockProvider::with_devices(
                [(10, acacia_input::provider::PlatformUserId::new(7)), (11, None)]
                    .into_iter()
                    .map(|(id, platform_user)| acacia_input::provider::InputDeviceDescription {
                        id: InputDeviceId(id),
                        layout: "Gamepad".into(),
                        name: "Test pad".into(),
                        platform_user,
                        controls: Vec::new(),
                    })
                    .collect(),
            ),
        ));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_device_platform_user(10), 7);
        assert_eq!(acacia_input_device_platform_user(11), 0);
        assert_eq!(acacia_input_device_platform_user(99), 0);
    })
    .expect("no world is bound");
    assert_eq!(acacia_input_device_platform_user(10), 0);
}

#[test]
fn user_platform_user_reads_only_paired_device() {
    let mut world = setup_world_with_input();
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .set_provider(Box::new(
            acacia_input::provider::MockProvider::with_devices(
                [
                    (10, acacia_input::provider::PlatformUserId::new(7)),
                    (11, acacia_input::provider::PlatformUserId::new(9)),
                ]
                .into_iter()
                    .map(|(id, platform_user)| acacia_input::provider::InputDeviceDescription {
                        id: InputDeviceId(id),
                        layout: "Gamepad".into(),
                        name: "Test pad".into(),
                        platform_user,
                        controls: Vec::new(),
                    })
                    .collect(),
            ),
        ));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_pair_device(0, 10), StatusCode::Ok);
        assert_eq!(acacia_input_user_platform_user(0), 7);
    })
    .expect("no world is bound");
}
