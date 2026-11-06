use super::*;

#[test]
fn has_mouse_is_false_without_a_mouse_device() {
    use acacia_input::provider::{InputProvider, MockProvider};
    clear_world_ptr();
    assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
    assert_eq!(acacia_input_has_keyboard(), FfiBool::FALSE);
    let mut world = World::new();
    set_world_ptr(&mut world);
    assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
    world.insert_resource(InputResource::new());
    assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
    assert_eq!(acacia_input_has_keyboard(), FfiBool::FALSE);
    let devices = MockProvider::with_keyboard_and_mouse().devices().to_vec();
    world
        .resource_mut::<InputResource>()
        .add_provider(Box::new(MockProvider::with_devices(vec![
            devices[0].clone(),
        ])));
    assert_eq!(acacia_input_has_keyboard(), FfiBool::TRUE);
    assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
    world
        .resource_mut::<InputResource>()
        .add_provider(Box::new(MockProvider::with_devices(vec![
            devices[1].clone(),
        ])));
    assert_eq!(acacia_input_has_mouse(), FfiBool::TRUE);
    world.resource_mut::<InputResource>().providers.clear();
    assert_eq!(acacia_input_has_mouse(), FfiBool::FALSE);
    assert_eq!(acacia_input_has_keyboard(), FfiBool::FALSE);
    clear_world_ptr();
}
