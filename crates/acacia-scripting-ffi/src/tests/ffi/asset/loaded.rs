use crate::ffi::asset::loaded::{loaded_asset_info, register_loaded_asset_query};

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
