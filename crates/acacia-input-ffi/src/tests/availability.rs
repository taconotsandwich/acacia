use super::*;

#[test]
fn has_mouse_is_false_without_a_mouse_device() {
    use acacia_input::provider::{InputProvider, MockProvider};
    assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
    assert_eq!(acacia_input_has_keyboard(), FfiBool::FALSE);
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
        scope.with_mut(|world| world.insert_resource(InputResource::new()));
        assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
        assert_eq!(acacia_input_has_keyboard(), FfiBool::FALSE);
        let devices = MockProvider::with_keyboard_and_mouse().devices().to_vec();
        scope.with_mut(|world| {
            world
                .resource_mut::<InputResource>()
                .add_provider(Box::new(MockProvider::with_devices(vec![devices[0].clone()])));
        });
        assert_eq!(acacia_input_has_keyboard(), FfiBool::TRUE);
        assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
        scope.with_mut(|world| {
            world
                .resource_mut::<InputResource>()
                .add_provider(Box::new(MockProvider::with_devices(vec![devices[1].clone()])));
        });
        assert_eq!(acacia_input_has_mouse(), FfiBool::TRUE);
        scope.with_mut(|world| world.resource_mut::<InputResource>().providers.clear());
        assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
        assert_eq!(acacia_input_has_keyboard(), FfiBool::FALSE);
    })
    .expect("no world is bound");
}
