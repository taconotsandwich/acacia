use super::*;
use acacia_ffi_abi::out_value;
use acacia_scripting_core::StatusCode;

#[test]
fn lightmap_asset_values_preserve_dimensions_half_bits_and_buffer_bounds() {
    crate::register();
    use acacia_loader::{Handle, UntypedHandle};
    let data = acacia_light3d::LightmapData::new([2, 3], vec![0x3c00; 96]).unwrap();
    let expected = data.rgba16_float().to_vec();
    let handle = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, data));
    let handle = acacia_scripting_core::assets::alloc_asset_handle(UntypedHandle::from_typed(&handle));
    // SAFETY: a null value buffer is a size query; nothing is written there.
    let (count, dimensions) =
        out_value(|out| unsafe { acacia_lightmap_data_values(handle, out, std::ptr::null_mut(), 0) });
    assert_eq!(dimensions, [2, 3]);
    assert_eq!(count as usize, expected.len());
    let mut values = vec![0; count as usize];
    // SAFETY: `values` holds `count` writable u16 slots.
    let (written, _) = out_value(|out| unsafe { acacia_lightmap_data_values(handle, out, values.as_mut_ptr(), count) });
    assert_eq!(written, count);
    assert_eq!(values, expected);
    let mut too_small = [0xbeef];
    // SAFETY: `too_small` holds one writable u16 slot.
    let status = unsafe { acacia_lightmap_data_values(handle, Out::null(), too_small.as_mut_ptr(), 1) };
    assert_eq!(status, -1);
    assert_eq!(too_small, [0xbeef]);
    assert_eq!(
        acacia_scripting_ffi::ffi::asset::acacia_asset_handle_release(handle),
        StatusCode::Ok
    );
}
