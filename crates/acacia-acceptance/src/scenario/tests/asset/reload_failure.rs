use acacia_loader::{AssetError, AssetEvent, HandleState, TextAsset};

use super::reload_support::{
    asset_scope, reload_catalog, reload_id, PrefixLoader, REVIEWED_REJECTION,
};

#[test]
fn failed_reload_preserves_the_prior_loaded_asset_and_reports_only_failure() {
    let (mut scope, root) = asset_scope();
    let mut server = scope.asset_server().unwrap().server_mut().unwrap();
    let id = reload_id();
    server.register_loader(PrefixLoader::rejecting_b());
    server.add_catalog(reload_catalog(id, "asset.b", "TextAsset"));
    let handle = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(handle.get().unwrap().text, "b:old");
    server.drain_events();

    let error = server.perform_reload(id, b"reject").unwrap_err();

    assert!(matches!(
        error,
        AssetError::Deserialize(ref message) if message == REVIEWED_REJECTION
    ));
    assert_eq!(handle.state(), HandleState::Loaded);
    assert_eq!(handle.get().unwrap().text, "b:old");
    let events = server.drain_events();
    assert_eq!(events.len(), 1);
    assert!(matches!(
        &events[0],
        AssetEvent::ReloadFailed {
            id: event_id,
            error,
        } if *event_id == id
            && matches!(
                error.as_ref(),
                AssetError::Deserialize(message)
                    if message == REVIEWED_REJECTION
            )
    ));

    drop(server);
    assert!(scope.teardown().unwrap().is_success());
    assert!(!root.exists());
}
