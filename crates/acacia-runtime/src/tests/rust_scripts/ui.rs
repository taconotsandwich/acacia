//! What the UI presentation surface looks like to declared script access.
//!
//! A script reaches the UI through three names -- two resources it declares
//! `resource_read`/`resource_write` on and one event it declares `event_read`
//! on -- and each of those names has to resolve to the host's own type, with
//! the host's own layout, or not resolve at all. There is no third answer: a
//! declared name the host cannot resolve is a hard load error, which is what
//! makes a player without the UI package refuse a UI script rather than run it
//! against nothing.

#[cfg(feature = "acacia-ui")]
use std::any::TypeId;

use crate::rust_scripts::wiring;

#[test]
fn a_name_the_host_does_not_expose_resolves_to_nothing() {
    let resources = wiring::build_resource_access_registry();
    let events = wiring::build_event_access_registry();

    assert!(
        resources.resolve("UiDocumentStore").is_none(),
        "the allowlist is the whole answer: a resource the host holds but does \
         not expose is not reachable by naming it"
    );
    assert!(events.resolve("UiPresentationCommands").is_none());
}

/// The two presentation resources resolve to the host's own types, carrying
/// the host's `size_of`/`align_of`.
///
/// The layout is the point: a plugin's declaration bakes the layout it compiled
/// against, and resolution compares it with this. Equal layouts are what make
/// handing a plugin a `&mut` to a host resource sound, and the comparison is
/// what turns a mismatch into a refusal instead of a corrupted resource.
#[cfg(feature = "acacia-ui")]
#[test]
fn the_presentation_resources_resolve_to_the_hosts_own_types_and_layouts() {
    use acacia_ui::script::{UiPresentationCommands, UiPresentationSnapshot};

    let resources = wiring::build_resource_access_registry();

    let commands = resources
        .resolve("UiPresentationCommands")
        .expect("a player with the UI package exposes the command queue");
    assert_eq!(commands.type_id(), TypeId::of::<UiPresentationCommands>());
    assert_eq!(commands.size(), size_of::<UiPresentationCommands>());
    assert_eq!(commands.align(), align_of::<UiPresentationCommands>());

    let snapshot = resources
        .resolve("UiPresentationSnapshot")
        .expect("a player with the UI package exposes the published snapshot");
    assert_eq!(snapshot.type_id(), TypeId::of::<UiPresentationSnapshot>());
    assert_eq!(snapshot.size(), size_of::<UiPresentationSnapshot>());
    assert_eq!(snapshot.align(), align_of::<UiPresentationSnapshot>());
}

/// The action event resolves to the script-facing wrapper rather than to the
/// canonical wire record that shares its name.
///
/// The two are one fact in two shapes, and only one of them is an ECS event.
/// A declaration naming `UiActionEvent` means the one a script can actually
/// read.
#[cfg(feature = "acacia-ui")]
#[test]
fn the_action_event_resolves_to_the_event_a_script_can_read() {
    let events = wiring::build_event_access_registry();

    let action = events
        .resolve("UiActionEvent")
        .expect("a player with the UI package exposes the action stream");
    assert_eq!(
        action.type_id(),
        TypeId::of::<acacia_ui::script::UiActionEvent>()
    );
    assert_ne!(
        action.type_id(),
        TypeId::of::<acacia_ui_api::UiActionEvent>(),
        "the canonical wire record is not an event and is not what a \
         declaration reaches"
    );
    assert_eq!(action.size(), size_of::<acacia_ui::script::UiActionEvent>());
    assert_eq!(
        action.align(),
        align_of::<acacia_ui::script::UiActionEvent>()
    );
}

/// Without the UI package there is nothing to name.
///
/// A script declaring the presentation surface then fails to load, which is
/// the intended answer: the player it was packaged for does not have the
/// package it was written against.
#[cfg(not(feature = "acacia-ui"))]
#[test]
fn without_the_ui_package_the_presentation_names_do_not_resolve() {
    let resources = wiring::build_resource_access_registry();
    let events = wiring::build_event_access_registry();

    assert!(resources.resolve("UiPresentationCommands").is_none());
    assert!(resources.resolve("UiPresentationSnapshot").is_none());
    assert!(events.resolve("UiActionEvent").is_none());
}
