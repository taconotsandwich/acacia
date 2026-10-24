use super::*;
use acacia_scripting_core::StatusCode;

#[test]
fn lightmap_asset_bytes_match_the_directional_codec() {
    use acacia_loader::{Handle, UntypedHandle};
    let data = acacia_light3d::LightmapData::new([2, 3], vec![0x3c00; 96]).unwrap();
    let expected = data.encode();
    let handle = Handle::new(acacia_core::AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(data));
    let handle =
        acacia_scripting_core::assets::alloc_asset_handle(UntypedHandle::from_typed(&handle));
    let length = unsafe { acacia_lightmap_data_bytes(handle, std::ptr::null_mut(), 0) };
    let mut bytes = vec![0; length as usize];
    assert_eq!(
        unsafe { acacia_lightmap_data_bytes(handle, bytes.as_mut_ptr(), length) },
        length
    );
    assert_eq!(bytes, expected);
    assert_eq!(
        crate::ffi::asset::acacia_handle_release(handle),
        StatusCode::Ok
    );
}
