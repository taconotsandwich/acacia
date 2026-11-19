//! The managed `SaveReferenceOrderTests` upgrade cases: a reference object an upgrade reads
//! from a dropped key is the one object the rest of the tree shares, even when its first
//! occurrence sits in a key no field reads.

use crate::references::{Ability, ITreeAbility, TreeChain, TreeDash};
use crate::tree_object;
use acacia_tree::{LoadMode, Shared, StoredFields, Table, Upgradable, Value};

/// What an older build saved: `pinned` holds the `$id`, `recent` a `$ref` to it.
#[derive(Debug, Default)]
struct PinnedSaveV1 {
    pinned: Option<Ability>,
    quests: Vec<Ability>,
    recent: Option<Ability>,
    spare: Option<Ability>,
}

tree_object!(
    PinnedSaveV1,
    "Acacia.Engine.Tests.PinnedSaveV1",
    [pinned, quests, recent, spare]
);

/// `pinned`, `recent` and `spare` dropped; the upgrade reads them, `recent` first.
#[derive(Debug, Default)]
struct PinnedSave {
    quests: Vec<Ability>,
    recent: Option<Ability>,
    pinned: Option<Ability>,
    spare: Option<Ability>,
}

impl Upgradable for PinnedSave {
    fn upgrade(&mut self, _: i32, stored: &mut StoredFields<'_, '_>) {
        self.recent = stored.try_get("recent");
        self.pinned = stored.try_get("pinned");
        self.spare = stored.try_get("spare");
    }
}

tree_object!(
    PinnedSave,
    "Acacia.Engine.Tests.PinnedSave",
    version = 2,
    upgrade = true,
    callbacks = false,
    [quests]
);

/// Reads a reference that fails after its object is built, then the same object again.
#[derive(Debug, Default)]
struct RetryProbe {
    label: String,
    kept: Option<Ability>,
    broken: Option<Ability>,
    again: Option<Ability>,
    kept_again: Option<Ability>,
}

impl Upgradable for RetryProbe {
    fn upgrade(&mut self, _: i32, stored: &mut StoredFields<'_, '_>) {
        self.kept = stored.try_get("kept");
        self.broken = stored.try_get("broken");
        self.again = stored.try_get("again");
        self.kept_again = stored.try_get("keptAgain");
    }
}

tree_object!(
    RetryProbe,
    "Tests.RetryProbe",
    version = 1,
    upgrade = true,
    callbacks = false,
    [label]
);

fn chain(label: &str) -> Ability {
    Shared::new(ITreeAbility::Chain(TreeChain {
        label: String::from(label),
        next: None,
    }))
}

fn label_of(ability: &Ability) -> String {
    match &*ability.borrow() {
        ITreeAbility::Chain(chain) => chain.label.clone(),
        other => panic!("expected a chain, found {other:?}"),
    }
}

fn same(left: Option<&Ability>, right: Option<&Ability>) -> bool {
    matches!((left, right), (Some(left), Some(right)) if left.ptr_eq(right))
}

#[test]
fn upgrade_reads_a_removed_ref_whose_first_occurrence_is_not_read_yet() {
    let wolf = chain("wolf");
    let mut old = PinnedSaveV1 {
        pinned: Some(wolf.clone()),
        recent: Some(wolf),
        ..PinnedSaveV1::default()
    };
    let bytes = acacia_tree::write(&mut old).expect("writes");

    let save: PinnedSave = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");

    assert_eq!(save.recent.as_ref().map(label_of).as_deref(), Some("wolf"));
    assert!(same(save.recent.as_ref(), save.pinned.as_ref()));
}

#[test]
fn upgrade_shares_a_dropped_first_occurrence_with_the_fields() {
    let wolf = chain("wolf");
    let mut old = PinnedSaveV1 {
        pinned: Some(wolf.clone()),
        quests: vec![wolf.clone()],
        recent: Some(wolf),
        spare: Some(Shared::new(ITreeAbility::Dash(TreeDash { distance: 4.0 }))),
    };
    let bytes = acacia_tree::write(&mut old).expect("writes");

    let save: PinnedSave = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");

    assert_eq!(label_of(&save.quests[0]), "wolf");
    assert!(same(save.quests.first(), save.recent.as_ref()));
    assert!(same(save.quests.first(), save.pinned.as_ref()));
    let spare = save.spare.expect("spare");
    assert!(
        matches!(&*spare.borrow(), ITreeAbility::Dash(TreeDash { distance }) if *distance == 4.0)
    );
}

#[test]
fn a_failed_try_get_forgets_only_the_objects_it_built() {
    fn entry(key: &str, value: Value) -> (String, Value) {
        (String::from(key), value)
    }
    fn reference(id: i64) -> Value {
        Value::Table(Table::from([entry("$ref", Value::Integer(id))]))
    }
    let kept = Table::from([
        entry("$id", Value::Integer(2)),
        entry(
            "$type",
            Value::String(String::from("Acacia.Engine.Tests.TreeDash")),
        ),
        entry("distance", Value::Float(3.0)),
    ]);
    let broken = Table::from([
        entry("$id", Value::Integer(1)),
        entry(
            "$type",
            Value::String(String::from("Acacia.Engine.Tests.TreeChain")),
        ),
        entry("label", Value::String(String::from("x"))),
        entry("next", Value::Integer(5)),
    ]);
    let stored = Table::from([
        entry("again", reference(1)),
        entry("broken", Value::Table(broken)),
        entry("kept", Value::Table(kept)),
        entry("keptAgain", reference(2)),
    ]);
    let mut probe = RetryProbe::default();

    acacia_tree::read_table_into(&stored, &mut probe, LoadMode::Strict).expect("reads");

    assert!(probe.broken.is_none());
    assert!(
        probe.again.is_none(),
        "the failed object is read again, and fails again"
    );
    assert!(same(probe.kept.as_ref(), probe.kept_again.as_ref()));
}
