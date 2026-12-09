use super::gpu_driven_instance_entries;

#[test]
fn gpu_driven_instance_entries_enable_dynamic_offset_only_on_visible_binding() {
    let entries = gpu_driven_instance_entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].binding, 1);
    assert!(matches!(
        entries[0].ty,
        acacia_rhi::BindingType::Buffer {
            has_dynamic_offset: false,
            ..
        }
    ));
    assert_eq!(entries[1].binding, 2);
    assert!(matches!(
        entries[1].ty,
        acacia_rhi::BindingType::Buffer {
            has_dynamic_offset: true,
            ..
        }
    ));
}
