use crate::ffi::asset::loaded::info::TextureInfo;
use crate::ffi::asset::loaded::{
    acacia_texture_asset_format, acacia_texture_asset_height, acacia_texture_asset_mip_count,
    acacia_texture_asset_width, loaded_asset_info, register_loaded_asset_query,
};

#[test]
fn loaded_asset_queries_are_typed_and_receive_the_original_handle() {
    #[derive(Debug, PartialEq)]
    struct Info(u64);
    struct Unregistered;

    register_loaded_asset_query::<Info>(|handle| (handle == 42).then_some(Info(handle)));

    assert_eq!(loaded_asset_info::<Info>(42), Some(Info(42)));
    assert_eq!(loaded_asset_info::<Info>(43), None);
    assert!(loaded_asset_info::<Unregistered>(42).is_none());
}

const TEXTURE: u64 = 0x7e57_0001;

/// The only texture this crate's tests register: one handle answers.
fn test_texture(handle: u64) -> Option<TextureInfo> {
    (handle == TEXTURE).then_some(TextureInfo {
        width: 640,
        height: 360,
        format: 2,
        mip_count: 7,
    })
}

#[test]
fn texture_queries_answer_a_loaded_texture_and_refuse_any_other_handle() {
    register_loaded_asset_query::<TextureInfo>(test_texture);
    let queries = [
        acacia_texture_asset_width,
        acacia_texture_asset_height,
        acacia_texture_asset_format,
        acacia_texture_asset_mip_count,
    ];
    assert_eq!(queries.map(|query| query(TEXTURE)), [640, 360, 2, 7]);
    assert_eq!(queries.map(|query| query(TEXTURE + 1)), [-1; 4]);
}
