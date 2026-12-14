use crate::test_helpers::backend::Fixture;
use acacia_rhi::BindGroupLayoutDescriptor;

#[test]
fn a_layout_serves_only_the_device_that_made_it_until_it_is_destroyed() {
    let maker = Fixture::new();
    let other = Fixture::new();
    let layout = maker
        .gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor::new(vec![]))
        .unwrap();

    assert!(layout.on_device(&maker.gpu));
    assert!(layout.on_device(&maker.gpu.clone()), "clones share the device");
    assert!(!layout.on_device(&other.gpu));
    layout.destroy();
    assert!(!layout.on_device(&maker.gpu));
}

#[test]
fn distinct_bind_group_layouts_are_not_equal_even_with_matching_descriptors() {
    let fixture = Fixture::new();
    let first = fixture
        .gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor::new(vec![]))
        .unwrap();
    let second = fixture
        .gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor::new(vec![]))
        .unwrap();

    assert_eq!(first, first.clone());
    assert_ne!(first, second);
}
