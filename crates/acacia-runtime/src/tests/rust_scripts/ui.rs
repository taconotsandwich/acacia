//! What the UI surface looks like to declared script access.
//!
//! Scripts reach mounted UI documents through world-exclusive
//! `ScriptCtx::ui_document(canvas)` rather than declared ECS resources or event
//! streams, so internal UI store types and legacy presentation resource names
//! do not resolve through the declared access registries. The reader's media
//! preferences are a service, which a script declares like any other.

use crate::rust_scripts::wiring;

#[test]
fn a_name_the_host_does_not_expose_resolves_to_nothing() {
    let resources = wiring::build_resource_access_registry();
    let events = wiring::build_event_access_registry();

    assert!(
        resources.resolve("UIDocumentStore").is_none(),
        "the allowlist is the whole answer: a resource the host holds but does \
         not expose is not reachable by naming it"
    );
    assert!(resources.resolve("UIPresentationCommands").is_none());
    assert!(resources.resolve("UIPresentationSnapshot").is_none());
    assert!(events.resolve("UIPresentationCommands").is_none());
}

#[cfg(feature = "acacia-ui")]
#[test]
fn the_media_preferences_resolve_by_name() {
    let resources = wiring::build_resource_access_registry();

    assert!(resources.resolve("UIMediaPreferences").is_some());
}

#[cfg(feature = "acacia-ui")]
#[test]
fn ui_action_event_is_not_exposed_as_an_ecs_event() {
    let events = wiring::build_event_access_registry();
    assert!(events.resolve("UIActionEvent").is_none());
}

#[cfg(not(feature = "acacia-ui"))]
#[test]
fn without_the_ui_package_ui_names_do_not_resolve() {
    let resources = wiring::build_resource_access_registry();
    let events = wiring::build_event_access_registry();

    assert!(resources.resolve("UIDocumentStore").is_none());
    assert!(resources.resolve("UIPresentationCommands").is_none());
    assert!(resources.resolve("UIPresentationSnapshot").is_none());
    assert!(resources.resolve("UIMediaPreferences").is_none());
    assert!(events.resolve("UIActionEvent").is_none());
}
