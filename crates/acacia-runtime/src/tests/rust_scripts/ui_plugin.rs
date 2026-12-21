use acacia_app::App;
use acacia_ecs::Entity;
use acacia_script_fields::PendingScriptFields;
use acacia_ui_api::UICommandError;
use acacia_ui_mount::UIDocumentStore;

#[path = "fixtures/ui/mod.rs"]
mod script_fixture;
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};

const READER: &str = "acacia_runtime::Reader";
const DRIVER: &str = "acacia_runtime::Driver";

#[cfg(feature = "test-support")]
#[path = "ui_plugin/mounted.rs"]
mod mounted;
#[path = "ui_plugin/quit.rs"]
mod quit;

/// Author `script` on `entity`, exactly as a node loader stages one.
fn author_on(app: &mut App, entity: Entity, script: &str) {
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        script.to_owned(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        true,
    );
    app.world.add_component(entity, pending);
}

/// Author `script` on a fresh entity, exactly as a node loader stages one,
/// and return the entity.
fn author_on_new(app: &mut App, script: &str) -> Entity {
    let entity = app.world.spawn();
    author_on(app, entity, script);
    entity
}

#[test]
fn a_linked_script_drives_the_dom_surface_and_declared_scripts_are_refused() {
    let _fixture_guard = super::fixtures::lock_fixtures();
    let mut app = super::fixture_app();
    script_fixture::script_ui_plugin_reset();

    app.add_resource(UIDocumentStore::new());
    wire_native_rust_scripts(&mut app).expect("wiring linked native scripts must succeed");

    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app, READER);
    author_on_new(&mut app, DRIVER);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    app.run_once();

    // The declared-access script entered update and faulted inside `ui_document`.
    assert_eq!(
        script_fixture::script_ui_plugin_declared_entries(),
        1,
        "the declared script must have attempted ui_document"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_declared_completed(),
        0,
        "declared-access scripts must be refused by ui_document"
    );

    // The exclusive script completed its DOM queries against the unmounted canvas.
    assert_eq!(
        script_fixture::script_ui_plugin_driver_updates(),
        1,
        "the exclusive script must have ticked"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_driver_completed(),
        1,
        "the exclusive script must complete ui_document calls without faulting"
    );
    assert!(
        !script_fixture::script_ui_plugin_driver_mounted(),
        "an unmounted canvas reports is_mounted() == false"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_driver_create_error(),
        UICommandError::UnknownElement.to_u32(),
        "create_element on an unmounted canvas is refused as unknown"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_driver_binding_error(),
        UICommandError::UnknownElement.to_u32(),
        "get_binding on an unmounted canvas is refused as unknown"
    );

    app.update();

    assert_eq!(script_fixture::script_ui_plugin_declared_entries(), 2);
    assert_eq!(script_fixture::script_ui_plugin_declared_completed(), 0);
    assert_eq!(script_fixture::script_ui_plugin_driver_updates(), 2);
    assert_eq!(script_fixture::script_ui_plugin_driver_completed(), 2);
}
