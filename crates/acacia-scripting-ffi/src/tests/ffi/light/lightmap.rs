use super::*;
use acacia_scripting_core::StatusCode;

#[test]
fn lightmap_asset_values_preserve_dimensions_half_bits_and_buffer_bounds() {
    use acacia_loader::{Handle, UntypedHandle};
    let data = acacia_light3d::LightmapData::new([2, 3], vec![0x3c00; 96]).unwrap();
    let expected = data.rgba16_float().to_vec();
    let handle = Handle::new(acacia_core::AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(data));
    let handle =
        acacia_scripting_core::assets::alloc_asset_handle(UntypedHandle::from_typed(&handle));
    let mut dimensions = [0; 2];
    let count = unsafe {
        acacia_lightmap_data_values(handle, dimensions.as_mut_ptr(), std::ptr::null_mut(), 0)
    };
    assert_eq!(dimensions, [2, 3]);
    assert_eq!(count as usize, expected.len());
    let mut values = vec![0; count as usize];
    assert_eq!(
        unsafe {
            acacia_lightmap_data_values(handle, dimensions.as_mut_ptr(), values.as_mut_ptr(), count)
        },
        count
    );
    assert_eq!(values, expected);
    let mut too_small = [0xbeef];
    assert_eq!(
        unsafe {
            acacia_lightmap_data_values(handle, std::ptr::null_mut(), too_small.as_mut_ptr(), 1)
        },
        -1
    );
    assert_eq!(too_small, [0xbeef]);
    assert_eq!(
        crate::ffi::asset::acacia_handle_release(handle),
        StatusCode::Ok
    );
}
