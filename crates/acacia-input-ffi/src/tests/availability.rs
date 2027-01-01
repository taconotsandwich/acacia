use super::*;

#[test]
fn has_mouse_is_false_without_a_mouse_device() {
    use acacia_input::provider::{InputProvider, MockProvider};
    assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
    assert_eq!(acacia_input_has_keyboard(), FfiBool::FALSE);
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
        scope.with_mut(|world| world.insert_resource(acacia_input::engine::input_new()));
        assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
        assert_eq!(acacia_input_has_keyboard(), FfiBool::FALSE);
        let devices = MockProvider::with_keyboard_and_mouse().devices().to_vec();
        scope.with_mut(|world| {
            InputState::of_mut(&mut world.resource_mut::<Input>())
                .add_provider(Box::new(MockProvider::with_devices(vec![devices[0].clone()])));
        });
        assert_eq!(acacia_input_has_keyboard(), FfiBool::TRUE);
        assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
        scope.with_mut(|world| {
            InputState::of_mut(&mut world.resource_mut::<Input>())
                .add_provider(Box::new(MockProvider::with_devices(vec![devices[1].clone()])));
        });
        assert_eq!(acacia_input_has_mouse(), FfiBool::TRUE);
        scope.with_mut(|world| InputState::of_mut(&mut world.resource_mut::<Input>()).providers.clear());
        assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
        assert_eq!(acacia_input_has_keyboard(), FfiBool::FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn touchscreen_available_reflects_touchscreen_provider() {
    use acacia_input::provider::{InputDeviceDescription, MockProvider};
    let mut world = setup_world_with_input();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_input_touchscreen_available(), 0);
        scope.with_mut(|world| {
            InputState::of_mut(&mut world.resource_mut::<Input>()).add_provider(Box::new(MockProvider::with_devices(
                vec![InputDeviceDescription {
                    id: InputDeviceId(9),
                    layout: "TouchScreen".into(),
                    name: "Touch".into(),
                    platform_user: None,
                    controls: Vec::new(),
                }],
            )));
        });
        assert_eq!(acacia_input_touchscreen_available(), 1);
    })
    .expect("no world is bound");
}
