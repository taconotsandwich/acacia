//! The macro's own support names must never be resolved in the author's module.
//! The expansion writes exactly two kinds of identifier that could collide with
//! one: the autoref carrier `Probe` the callback probes are built on, and the
//! probe traits whose methods those callsites call. A script named after either
//! has to register and dispatch like any other.

use acacia_script_rs::{combine, script, Callback, ScriptCtx, Update};

use super::{ctx, derived, id_of, load};

/// Named after the autoref carrier itself.
#[script]
#[derive(Default, Clone)]
struct Probe {
    ticks: u32,
}

impl Update for Probe {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.ticks += 1;
    }
}

/// Named after one of the probe traits the record builder puts in scope.
#[script]
#[derive(Default, Clone)]
struct UpdateSlot {
    ticks: u32,
}

impl Update for UpdateSlot {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.ticks += 1;
    }
}

#[test]
fn a_script_named_after_the_probe_carrier_dispatches() {
    let registry = load();
    let record = registry
        .get(id_of(&derived("Probe")))
        .expect("a script named Probe must register");
    assert_eq!(
        record.callback_mask(),
        combine([Callback::Update.mask_bit()])
    );

    let mut inst = Probe::default();
    let mut cx = ctx();
    let update = record.callback(Callback::Update).unwrap();
    // SAFETY: live instance and ctx.
    unsafe { update((&mut inst as *mut Probe).cast(), &mut cx as *mut ScriptCtx) };
    assert_eq!(inst.ticks, 1, "the thunk must reach this script's method");
}

#[test]
fn a_script_named_after_a_probe_trait_dispatches() {
    let registry = load();
    let record = registry
        .get(id_of(&derived("UpdateSlot")))
        .expect("a script named UpdateSlot must register");
    assert_eq!(
        record.callback_mask(),
        combine([Callback::Update.mask_bit()])
    );

    let mut inst = UpdateSlot::default();
    let mut cx = ctx();
    let update = record.callback(Callback::Update).unwrap();
    // SAFETY: live instance and ctx.
    unsafe {
        update(
            (&mut inst as *mut UpdateSlot).cast(),
            &mut cx as *mut ScriptCtx,
        )
    };
    assert_eq!(inst.ticks, 1, "the thunk must reach this script's method");
}
