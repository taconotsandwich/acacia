use alloc::string::ToString;
use alloc::vec::Vec;

use acacia_app::App;
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::{NativeScriptClaims, PendingScriptFields};

use crate::{
    native_data_registry, native_script_registry, route_pending_scripts, wire_scripts,
    AttachFailures, BootError,
};

use super::fixtures::{BAD_ABI_MANIFEST, SCRIPT_MANIFEST, SCRIPT_NAME};

#[test]
fn wire_scripts_installs_registries_and_claims() {
    let mut app = App::new();
    wire_scripts(&mut app, &SCRIPT_MANIFEST).expect("script manifest should wire");

    assert_eq!(
        native_script_registry(&app).expect("script registry").len(),
        1
    );
    assert_eq!(native_data_registry(&app).expect("data registry").len(), 0);
    assert_eq!(app.world.resource::<NativeScriptClaims>().len(), 1);
    assert!(app.world.get_resource::<TimeResource>().is_some());
}

#[test]
fn wire_scripts_rejects_abi_revision_mismatch() {
    let mut app = App::new();
    assert!(matches!(
        wire_scripts(&mut app, &BAD_ABI_MANIFEST),
        Err(BootError::Scripts(message)) if message.contains("ABI revision mismatch")
    ));
    assert!(native_data_registry(&app).is_none());
}

#[test]
fn wire_scripts_with_empty_manifest_installs_only_data_registry() {
    let mut app = App::new();
    wire_scripts(&mut app, &acacia_script_rs::ScriptManifest::EMPTY)
        .expect("empty manifest should wire");

    assert!(native_script_registry(&app).is_none());
    assert_eq!(native_data_registry(&app).expect("data registry").len(), 0);
    assert!(app.world.get_resource::<NativeScriptClaims>().is_none());
    assert!(app.world.get_resource::<TimeResource>().is_none());
}

#[test]
fn route_pending_scripts_reports_unknown_script_names() {
    let mut app = App::new();
    wire_scripts(&mut app, &SCRIPT_MANIFEST).expect("script manifest should wire");
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields("missing::Script".to_string(), Vec::new());
    app.world.add_component(entity, pending);

    route_pending_scripts(&mut app.world);

    let failures = app.world.resource::<AttachFailures>();
    assert_eq!(failures.0.len(), 1);
    assert!(failures.0[0].contains("missing::Script"));
    assert!(!failures.0[0].contains(SCRIPT_NAME));
}
