use super::*;

#[test]
fn coalesce_regions_checks_matching_access() {
    let read = crate::vulkan::barriers::mapping::buffer_mapping(acacia_rhi::BufferUse::TransferSource);
    let write = crate::vulkan::barriers::mapping::buffer_mapping(acacia_rhi::BufferUse::TransferDestination);
    let merged = coalesce_regions(vec![
        BufferRegion {
            start: 0,
            end: 64,
            access: read,
        },
        BufferRegion {
            start: 64,
            end: 128,
            access: read,
        },
    ]);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].end, 128);

    let split = coalesce_regions(vec![
        BufferRegion {
            start: 0,
            end: 64,
            access: read,
        },
        BufferRegion {
            start: 64,
            end: 128,
            access: write,
        },
    ]);
    assert_eq!(split.len(), 2);
}
