//! A bound callback calls the method on the attachment that bound it and on
//! no other, reports a panic as a script fault, and tells its keeper when the
//! attachment is gone.

use alloc::vec::Vec;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use acacia_ecs::Entity;

use super::script_component;
use crate::bound::{BoundCallback, BoundCallbackOutcome, install_bound_callback_host};
use crate::ctx::ScriptCtx;
use crate::export::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields};
use crate::field_access::{CaptureScriptFields, ScriptFieldValues};
use crate::test_harness::ScriptHarness;
use crate::test_support::{record, registry_of};

/// Keeps what it was called with, and panics on a negative value.
#[derive(Default, Clone)]
struct Listener {
    heard: Vec<i32>,
}

script_component!(Listener);

impl DeserializeFields for Listener {
    fn acacia_deserialize_fields(&mut self, _fields: &AuthoredScriptFields) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl CaptureScriptFields for Listener {
    fn acacia_capture_fields(&self) -> ScriptFieldValues {
        Vec::new()
    }
}

impl Listener {
    fn hear(&mut self, _cx: &mut ScriptCtx<'_>, value: &mut i32) {
        assert!(*value >= 0, "Listener refuses {value}");
        self.heard.push(*value);
        *value += 1;
    }
}

/// Another script type, for a callback bound under the wrong one.
#[derive(Default, Clone)]
struct Other;

script_component!(Other);

impl DeserializeFields for Other {
    fn acacia_deserialize_fields(&mut self, _fields: &AuthoredScriptFields) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl CaptureScriptFields for Other {
    fn acacia_capture_fields(&self) -> ScriptFieldValues {
        Vec::new()
    }
}

/// A harness with two nodes, each carrying a `Listener`.
fn listeners() -> (ScriptHarness, Entity, Entity) {
    let mut harness = ScriptHarness::from_registry(registry_of(&[
        record!(Listener, Listener::name()),
        record!(Other, Other::name()),
    ]));
    let first = harness.spawn();
    harness.attach(first, Listener::default());
    let second = harness.spawn();
    harness.attach(second, Listener::default());
    (harness, first, second)
}

fn bind(harness: &mut ScriptHarness, node: Entity) -> BoundCallback<i32> {
    harness
        .script::<Listener, _>(node, |_, cx| BoundCallback::bind(cx, "Listener call", Listener::hear))
        .expect("a script instance binds its method")
}

fn heard(harness: &mut ScriptHarness, node: Entity) -> Vec<i32> {
    harness.script::<Listener, _>(node, |listener, _| listener.heard.clone())
}

#[test]
fn a_context_of_no_script_instance_binds_nothing() {
    let (mut harness, first, _) = listeners();
    let bound = harness.ctx(first, |cx| {
        BoundCallback::<i32>::bind(cx, "Listener call", Listener::hear)
    });
    assert!(bound.is_none());
}

#[test]
fn invoke_calls_the_method_on_the_attachment_that_bound_it() {
    let (mut harness, first, second) = listeners();
    let callback = bind(&mut harness, first);
    let other = bind(&mut harness, second);
    assert_ne!(callback.attachment_identity(), other.attachment_identity());

    let mut value = 5;
    let outcome = harness.run_system(|world| {
        assert!(callback.is_attached(world));
        assert!(callback.is_enabled(world));
        callback.invoke(world, &mut value)
    });
    assert_eq!(outcome, BoundCallbackOutcome::Completed);
    assert_eq!(value, 6, "the method writes the argument");
    let again = harness.run_system(|world| callback.clone().invoke(world, &mut value));
    assert_eq!(again, BoundCallbackOutcome::Completed);
    assert_eq!(heard(&mut harness, first), [5, 6]);
    assert_eq!(heard(&mut harness, second), [] as [i32; 0]);
}

#[test]
fn a_disabled_instance_is_still_called_and_reports_disabled() {
    let (mut harness, first, _) = listeners();
    let callback = bind(&mut harness, first);
    harness.script::<Listener, _>(first, |_, cx| cx.set_script_enabled(false));
    let outcome = harness.run_system(|world| {
        assert!(callback.is_attached(world));
        assert!(!callback.is_enabled(world));
        callback.invoke(world, &mut 3)
    });
    assert_eq!(outcome, BoundCallbackOutcome::Completed);
    assert_eq!(heard(&mut harness, first), [3]);
}

#[test]
fn a_destroyed_attachment_is_detached_and_never_called() {
    let (mut harness, first, second) = listeners();
    let callback = bind(&mut harness, first);
    harness.destroy(first);
    let outcome = harness.run_system(|world| {
        assert!(!callback.is_attached(world));
        assert!(!callback.is_enabled(world));
        callback.invoke(world, &mut 1)
    });
    assert_eq!(outcome, BoundCallbackOutcome::Detached);
    assert_eq!(heard(&mut harness, second), [] as [i32; 0]);
}

#[test]
fn a_world_with_no_callback_host_calls_nothing() {
    let (mut harness, first, _) = listeners();
    let callback = bind(&mut harness, first);
    assert_eq!(
        callback.invoke(&mut harness.world, &mut 1),
        BoundCallbackOutcome::Detached
    );
    assert_eq!(heard(&mut harness, first), [] as [i32; 0]);
}

#[test]
fn a_host_of_another_script_image_calls_nothing() {
    let (mut harness, first, _) = listeners();
    let callback = bind(&mut harness, first);
    install_bound_callback_host(&mut harness.world, alloc::sync::Arc::new(registry_of(&[])));
    assert_eq!(
        callback.invoke(&mut harness.world, &mut 1),
        BoundCallbackOutcome::Detached
    );
    crate::bound::remove_bound_callback_host(&mut harness.world);
    assert_eq!(heard(&mut harness, first), [] as [i32; 0]);
}

#[test]
fn a_panic_in_the_method_is_a_script_fault() {
    let (mut harness, first, _) = listeners();
    let callback = bind(&mut harness, first);
    let mut outcome = None;
    let raised = catch_unwind(AssertUnwindSafe(|| {
        harness.run_system(|world| outcome = Some(callback.invoke(world, &mut -1)));
    }));
    assert!(raised.is_err(), "the fault fails the harness call");
    assert_eq!(outcome, Some(BoundCallbackOutcome::Faulted));
    let after = harness.run_system(|world| callback.invoke(world, &mut 2));
    assert_eq!(after, BoundCallbackOutcome::Completed);
    assert_eq!(heard(&mut harness, first), [2]);
}

#[test]
#[should_panic(expected = "`harness_game::Listener` faulted in Listener call on ")]
fn a_fault_names_the_operation_the_callback_was_bound_for() {
    let (mut harness, first, _) = listeners();
    let callback = bind(&mut harness, first);
    harness.run_system(|world| callback.invoke(world, &mut -1));
}

#[test]
#[should_panic(expected = "`harness_game::Listener` faulted in Other call on ")]
fn a_method_of_another_script_type_faults() {
    let (mut harness, first, _) = listeners();
    let callback = harness
        .script::<Listener, _>(first, |_, cx| {
            BoundCallback::<i32>::bind(cx, "Other call", |_: &mut Other, _: &mut ScriptCtx<'_>, _: &mut i32| {})
        })
        .expect("a script instance binds");
    harness.run_system(|world| callback.invoke(world, &mut 1));
}
