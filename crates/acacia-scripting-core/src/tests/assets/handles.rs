use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_loader::{Bytes, Text};

use crate::assets::{
    AssetOpError, add_asset_ref, alloc_asset_handle, asset_handles, binary_asset, binary_asset_len, handle_asset_id,
    handle_error_message, handle_progress, handle_state, release_asset_handle, store_loader_handle, text_asset,
};

fn loaded_text_handle(text: &str) -> u64 {
    let handle = Handle::<Text>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        Text::new(text.to_string())
    ));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

fn loaded_bytes_handle(bytes: &[u8]) -> u64 {
    let handle = Handle::<Bytes>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        Bytes::new(bytes.to_vec())
    ));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

#[test]
fn a_handle_lives_until_its_last_script_reference_goes() {
    let handle = loaded_text_handle("held");

    // The second reference keeps the entry alive across the first release.
    add_asset_ref(handle).unwrap();
    release_asset_handle(handle).unwrap();
    assert!(asset_handles().contains_key(&handle));
    assert_eq!(handle_state(handle).unwrap(), AssetState::Loaded);

    // The last release forgets it, and the handle stops resolving.
    release_asset_handle(handle).unwrap();
    assert!(!asset_handles().contains_key(&handle));
    assert!(matches!(release_asset_handle(handle), Err(AssetOpError::InvalidHandle)));
    assert!(matches!(add_asset_ref(handle), Err(AssetOpError::InvalidHandle)));
}

#[test]
fn an_unknown_handle_answers_invalid_handle() {
    let handle = u64::MAX;
    assert!(matches!(handle_asset_id(handle), Err(AssetOpError::InvalidHandle)));
    assert!(matches!(handle_state(handle), Err(AssetOpError::InvalidHandle)));
    assert!(matches!(handle_error_message(handle), Err(AssetOpError::InvalidHandle)));
    assert!(matches!(
        handle_progress(handle),
        Err(AssetOpError::InvalidAssetOrGroupHandle)
    ));
}

#[test]
fn a_live_handle_reports_its_asset_id() {
    let id = AssetId::new();
    let loader_handle = Handle::<Text>::new(id);
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&loader_handle));

    assert_eq!(handle_asset_id(handle).unwrap(), id);

    release_asset_handle(handle).unwrap();
    assert!(matches!(handle_asset_id(handle), Err(AssetOpError::InvalidHandle)));
}

#[test]
fn a_loaded_asset_reports_full_progress_and_no_error() {
    let handle = loaded_text_handle("done");

    assert_eq!(handle_state(handle).unwrap(), AssetState::Loaded);
    assert_eq!(handle_progress(handle).unwrap(), 1.0);
    assert_eq!(handle_error_message(handle).unwrap(), None);

    release_asset_handle(handle).unwrap();
}

#[test]
fn a_pending_asset_reports_no_progress() {
    let pending = Handle::<Text>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&pending);
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&pending));

    assert_eq!(handle_state(handle).unwrap(), AssetState::Loading);
    assert_eq!(handle_progress(handle).unwrap(), 0.0);

    release_asset_handle(handle).unwrap();
}

#[test]
fn a_payload_read_answers_only_for_its_own_asset_type() {
    let text = loaded_text_handle("story");
    let binary = loaded_bytes_handle(&[1, 2, 3, 4]);

    assert_eq!(text_asset(text).unwrap().text(), "story");
    assert_eq!(binary_asset(binary).unwrap().bytes(), vec![1, 2, 3, 4]);
    assert_eq!(binary_asset_len(binary).unwrap(), 4);

    // Reading a text asset as binary, or the other way round, is a refusal that
    // names the type the caller asked for.
    assert!(matches!(binary_asset(text), Err(AssetOpError::NotLoaded("Bytes"))));
    assert!(matches!(binary_asset_len(text), Err(AssetOpError::NotLoaded("Bytes"))));
    assert!(matches!(text_asset(binary), Err(AssetOpError::NotLoaded("Text"))));

    release_asset_handle(text).unwrap();
    release_asset_handle(binary).unwrap();
}

/// The table's loader handle lands in a slot of its asset type, a slot of
/// another type is left alone, and an unknown handle names nothing to store.
#[test]
fn a_script_handle_stores_its_loader_handle_into_a_typed_slot() {
    let handle = loaded_text_handle("bound");
    let id = handle_asset_id(handle).unwrap();
    let mut slot = Handle::<Text>::new(AssetId::new());
    let mut other = Handle::<Bytes>::new(AssetId::new());
    let other_id = other.id();

    assert!(store_loader_handle(handle, &mut slot).unwrap());
    assert_eq!(slot.id(), id);
    assert_eq!(slot.get().unwrap().text(), "bound");
    assert!(!store_loader_handle(handle, &mut other).unwrap());
    assert_eq!(other.id(), other_id);
    assert!(matches!(
        store_loader_handle(u64::MAX, &mut slot),
        Err(AssetOpError::InvalidHandle)
    ));
    release_asset_handle(handle).unwrap();
}
