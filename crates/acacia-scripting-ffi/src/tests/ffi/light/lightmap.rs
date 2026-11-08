use std::mem::MaybeUninit;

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
    let mut dimensions = MaybeUninit::<[u32; 2]>::uninit();
    // SAFETY: a null value buffer is a size query; nothing is written there.
    let count = unsafe {
        acacia_lightmap_data_values(handle, Some(&mut dimensions), std::ptr::null_mut(), 0)
    };
    // SAFETY: the export returned a count, so it wrote the dimensions.
    assert_eq!(unsafe { dimensions.assume_init() }, [2, 3]);
    assert_eq!(count as usize, expected.len());
    let mut values = vec![0; count as usize];
    // SAFETY: `values` holds `count` writable u16 slots.
    let written = unsafe {
        acacia_lightmap_data_values(handle, Some(&mut dimensions), values.as_mut_ptr(), count)
    };
    assert_eq!(written, count);
    assert_eq!(values, expected);
    let mut too_small = [0xbeef];
    // SAFETY: `too_small` holds one writable u16 slot.
    let status = unsafe { acacia_lightmap_data_values(handle, None, too_small.as_mut_ptr(), 1) };
    assert_eq!(status, -1);
    assert_eq!(too_small, [0xbeef]);
    assert_eq!(
        crate::ffi::asset::acacia_handle_release(handle),
        StatusCode::Ok
    );
}
