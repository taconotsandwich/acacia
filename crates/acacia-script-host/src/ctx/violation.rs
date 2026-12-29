//! The declared-access violation vocabulary: the out-of-view operations a
//! declared script can attempt, and the diagnostic wording each one produces.
//!
//! A declared script reaches the world through a narrowed view gated by its
//! resolved [`Access`](acacia_ecs::Access). Reaching *undeclared* data would
//! alias a concurrently-running worker, so the declared arm has no path to it -
//! every gate that fails raises a designed diagnostic instead. [`Violation`] is
//! the closed set of those failures; it exists to keep the two halves of each
//! message - what the script attempted, and the exact `#[script(access(..))]`
//! clause that would permit it - written once, side by side, so a new access axis
//! cannot ship with a diagnostic that names the wrong clause.

use alloc::format;
use alloc::string::String;

/// The exact out-of-view operation a declared-access violation is raised for, so
/// the diagnostic can name it and print the precise `#[script(access(..))]`
/// clause that would permit it. Each carries the offending component / resource /
/// event name (the registered component name via
/// [`Component::name`](acacia_ecs::Component::name), or the canonical
/// resource/event name).
#[derive(Clone, Copy)]
pub(super) enum Violation<'a> {
    /// Read an undeclared component column - fix is `read(<name>)`.
    ComponentRead(&'a str),
    /// Wrote an undeclared component column - fix is `write(<name>)`.
    ComponentWrite(&'a str),
    /// Read an undeclared resource - fix is `resource_read(<name>)`.
    ResourceRead(&'a str),
    /// Wrote an undeclared resource - fix is `resource_write(<name>)`.
    ResourceWrite(&'a str),
    /// Read an undeclared event stream - fix is `event_read(<name>)`.
    EventRead(&'a str),
}

impl Violation<'_> {
    /// The human phrase for the attempted operation and the access clause that
    /// would permit it, e.g. `("write component `Velocity`", "write(Velocity)")`.
    pub(super) fn describe(&self) -> (String, String) {
        match *self {
            Violation::ComponentRead(name) => (format!("read component `{name}`"), format!("read({name})")),
            Violation::ComponentWrite(name) => (format!("write component `{name}`"), format!("write({name})")),
            Violation::ResourceRead(name) => (format!("read resource `{name}`"), format!("resource_read({name})")),
            Violation::ResourceWrite(name) => (format!("write resource `{name}`"), format!("resource_write({name})")),
            Violation::EventRead(name) => (format!("read event `{name}`"), format!("event_read({name})")),
        }
    }
}

/// Guidance appended to the `instantiate` structural violation: the one operation
/// with no sound declared form, and where to move it instead.
pub(super) const INSTANTIATE_GUIDANCE: &str = "`instantiate` reserves a fresh entity - an \
    immediate allocator write that cannot be serialized against the other declared \
    scripts running concurrently without collapsing their parallelism. Reserve \
    entities from a world-exclusive lifecycle callback (`awake` / `on_enable` / \
    `on_disable` / `on_destroy`, or any `on_application_*` callback, all of which \
    run exclusively even for a declared script), or make this script exclusive by \
    removing its `#[script(access(..))]`.";

/// Guidance appended to the `Events::send` structural violation.
pub(super) const EVENT_SEND_GUIDANCE: &str = "`Events::send` writes an event queue that \
    other declared scripts may be reading concurrently, and there is no `event_write` \
    access clause to serialize it. Send from a world-exclusive lifecycle callback \
    (`awake` / `on_enable` / `on_disable` / `on_destroy`, or any `on_application_*` \
    callback), or make this script exclusive by removing its `#[script(access(..))]`.";

/// Guidance appended to the `Assets::add_catalog` structural violation.
pub(super) const ADD_CATALOG_GUIDANCE: &str = "`Assets::add_catalog` mutates the world's \
    `AssetServer` while other declared scripts may read it concurrently. Add catalogs from \
    a world-exclusive lifecycle callback (`awake` / `on_enable` / `on_disable` / \
    `on_destroy`, or any `on_application_*` callback), or make this script exclusive by \
    removing its `#[script(access(..))]`.";

/// Guidance appended to the `ui_document` structural violation.
#[cfg(feature = "ui")]
pub(super) const UI_DOCUMENT_GUIDANCE: &str = "`ui_document` reads mounted UI element \
    components and may reserve entities for newly created DOM nodes, so it requires \
    world-exclusive script access. Remove `#[script(access(..))]` from this script \
    or call `ui_document` from an exclusive lifecycle callback.";
