//! A callback fault fails the harness call that ran it, whichever pass that
//! was, and is raised once.

use alloc::string::String;
use alloc::vec;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use acacia_ecs::Entity;

use super::{harness, script_component};
use crate::callbacks::{
    Awake, FixedUpdate, LateUpdate, OnApplicationFocusGained, OnApplicationFocusLost, OnApplicationQuit,
    OnApplicationResumed, OnApplicationSuspended, OnDestroy, OnDisable, OnLowMemory, Start, Update,
};
use crate::ctx::ScriptCtx;
use crate::export::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields, FieldValue};
use crate::field_access::{CaptureScriptFields, ScriptFieldValues};
use crate::test_harness::ScriptHarness;

/// Panics in the callback its `fault_in` field names.
#[derive(Default, Clone)]
pub(super) struct Faulty {
    fault_in: String,
}

script_component!(Faulty);

impl Faulty {
    fn check(&self, callback: &str) {
        assert!(self.fault_in != callback, "Faulty faults in {callback}");
    }
}

impl DeserializeFields for Faulty {
    fn acacia_deserialize_fields(&mut self, fields: &AuthoredScriptFields) -> Result<(), AuthoredFieldError> {
        if let Some(fault_in) = <String as FieldValue>::read_authored(fields, "fault_in")? {
            self.fault_in = fault_in;
        }
        Ok(())
    }
}

impl CaptureScriptFields for Faulty {
    fn acacia_capture_fields(&self) -> ScriptFieldValues {
        vec![(String::from("fault_in"), self.fault_in.to_authored())]
    }
}

impl Awake for Faulty {
    fn awake(&mut self, _cx: &mut ScriptCtx) {
        self.check("Awake");
    }
}

impl Start for Faulty {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.check("Start");
    }
}

impl Update for Faulty {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.check("Update");
    }
}

impl FixedUpdate for Faulty {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx) {
        self.check("FixedUpdate");
    }
}

impl LateUpdate for Faulty {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        self.check("LateUpdate");
    }
}

impl OnDisable for Faulty {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        self.check("OnDisable");
    }
}

impl OnDestroy for Faulty {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        self.check("OnDestroy");
    }
}

impl OnApplicationQuit for Faulty {
    fn on_application_quit(&mut self, _cx: &mut ScriptCtx) {
        self.check("OnApplicationQuit");
    }
}

impl OnApplicationFocusGained for Faulty {
    fn on_application_focus_gained(&mut self, _cx: &mut ScriptCtx) {
        self.check("OnApplicationFocusGained");
    }
}

impl OnApplicationFocusLost for Faulty {
    fn on_application_focus_lost(&mut self, _cx: &mut ScriptCtx) {
        self.check("OnApplicationFocusLost");
    }
}

impl OnApplicationSuspended for Faulty {
    fn on_application_suspended(&mut self, _cx: &mut ScriptCtx) {
        self.check("OnApplicationSuspended");
    }
}

impl OnApplicationResumed for Faulty {
    fn on_application_resumed(&mut self, _cx: &mut ScriptCtx) {
        self.check("OnApplicationResumed");
    }
}

impl OnLowMemory for Faulty {
    fn on_low_memory(&mut self, _cx: &mut ScriptCtx) {
        self.check("OnLowMemory");
    }
}

/// A harness with one node carrying a `Faulty` that faults in `callback`.
fn faulty(callback: &str) -> (ScriptHarness, Entity) {
    let mut harness = harness();
    let node = harness.spawn();
    harness.attach(
        node,
        Faulty {
            fault_in: callback.into(),
        },
    );
    (harness, node)
}

/// [`faulty`], started by one update.
fn started(callback: &str) -> (ScriptHarness, Entity) {
    let (mut harness, node) = faulty(callback);
    harness.update();
    (harness, node)
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in Awake on ")]
fn attach_raises_a_fault() {
    faulty("Awake");
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in Start on ")]
fn update_raises_a_start_fault() {
    started("Start");
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in Update on ")]
fn update_raises_an_update_fault() {
    started("Update");
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in FixedUpdate on ")]
fn fixed_update_raises_a_fault() {
    started("FixedUpdate").0.fixed_update();
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in LateUpdate on ")]
fn late_update_raises_a_fault() {
    started("LateUpdate").0.late_update();
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in OnApplicationQuit on ")]
fn on_application_quit_raises_a_fault() {
    started("OnApplicationQuit").0.on_application_quit();
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in OnApplicationFocusGained on ")]
fn on_application_focus_gained_raises_a_fault() {
    started("OnApplicationFocusGained").0.on_application_focus_gained();
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in OnApplicationFocusLost on ")]
fn on_application_focus_lost_raises_a_fault() {
    started("OnApplicationFocusLost").0.on_application_focus_lost();
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in OnApplicationSuspended on ")]
fn on_application_suspended_raises_a_fault() {
    started("OnApplicationSuspended").0.on_application_suspended();
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in OnApplicationResumed on ")]
fn on_application_resumed_raises_a_fault() {
    started("OnApplicationResumed").0.on_application_resumed();
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in OnLowMemory on ")]
fn on_low_memory_raises_a_fault() {
    started("OnLowMemory").0.on_low_memory();
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in OnDestroy on ")]
fn destroy_raises_a_fault() {
    let (mut harness, node) = faulty("OnDestroy");
    harness.destroy(node);
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in OnDestroy on ")]
fn ctx_raises_a_fault_its_commands_caused() {
    let (mut harness, node) = faulty("OnDestroy");
    harness.ctx(node, |cx| cx.destroy(node));
}

#[test]
#[should_panic(expected = "`harness_game::Faulty` faulted in OnDisable on ")]
fn script_raises_a_fault_its_toggle_caused() {
    let (mut harness, node) = faulty("OnDisable");
    harness.script::<Faulty, _>(node, |_, cx| cx.set_script_enabled(false));
}

#[test]
fn a_fault_is_raised_once() {
    let (mut harness, node) = faulty("Update");
    let raised = catch_unwind(AssertUnwindSafe(|| harness.update()));
    assert!(raised.is_err(), "the Update fault fails the call");
    harness.script::<Faulty, _>(node, |faulty, _| faulty.fault_in.clear());
    harness.update();
    harness.late_update();
}
