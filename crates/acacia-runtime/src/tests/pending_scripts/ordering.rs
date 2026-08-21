use super::super::entries::PendingManagedScriptEntry;
use super::super::ordering::order_pending_script_entries;
use super::super::script_type_id_from_name;
use std::collections::BTreeMap;

fn entry(entity_bits: u64, script_name: &str) -> PendingManagedScriptEntry {
    PendingManagedScriptEntry {
        entity_bits,
        script_name: script_name.to_owned(),
        field_payload: Vec::new(),
    }
}

fn names(entries: &[PendingManagedScriptEntry]) -> Vec<&str> {
    entries
        .iter()
        .map(|entry| entry.script_name.as_str())
        .collect()
}

#[test]
fn required_scripts_are_ordered_before_dependents_per_entity() {
    let base = "Game.Base";
    let middle = "Game.Middle";
    let leaf = "Game.Leaf";
    let mut requirements = BTreeMap::new();
    requirements.insert(
        script_type_id_from_name(middle),
        vec![script_type_id_from_name(base)],
    );
    requirements.insert(
        script_type_id_from_name(leaf),
        vec![script_type_id_from_name(middle)],
    );

    let ordered = order_pending_script_entries(
        vec![entry(7, leaf), entry(7, middle), entry(7, base)],
        &requirements,
    );

    assert_eq!(names(&ordered.entries), [base, middle, leaf]);
    assert!(ordered.failures.is_empty());
}

#[test]
fn cyclic_requirements_are_reported_as_attachment_failures() {
    let left = "Game.Left";
    let right = "Game.Right";
    let mut requirements = BTreeMap::new();
    requirements.insert(
        script_type_id_from_name(left),
        vec![script_type_id_from_name(right)],
    );
    requirements.insert(
        script_type_id_from_name(right),
        vec![script_type_id_from_name(left)],
    );

    let ordered =
        order_pending_script_entries(vec![entry(7, left), entry(7, right)], &requirements);

    assert!(ordered.entries.is_empty());
    assert_eq!(ordered.failures.len(), 1);
    assert_eq!(names(&ordered.failures[0].entries), [left, right]);
    assert_eq!(ordered.failures[0].blocked_names, [left, right]);
}

#[test]
fn requirements_do_not_reorder_scripts_across_entities() {
    let required = "Game.Required";
    let dependent = "Game.Dependent";
    let requirements = BTreeMap::from([(
        script_type_id_from_name(dependent),
        vec![script_type_id_from_name(required)],
    )]);

    let ordered = order_pending_script_entries(
        vec![entry(3, dependent), entry(4, required), entry(4, dependent)],
        &requirements,
    );

    assert_eq!(
        ordered
            .entries
            .iter()
            .map(|entry| (entry.entity_bits, entry.script_name.as_str()))
            .collect::<Vec<_>>(),
        [(3, dependent), (4, required), (4, dependent)]
    );
    assert!(ordered.failures.is_empty());
}

#[test]
fn a_cycle_does_not_block_independent_scripts_on_the_same_entity() {
    let independent = "Game.Independent";
    let left = "Game.Left";
    let right = "Game.Right";
    let requirements = BTreeMap::from([
        (
            script_type_id_from_name(left),
            vec![script_type_id_from_name(right)],
        ),
        (
            script_type_id_from_name(right),
            vec![script_type_id_from_name(left)],
        ),
    ]);

    let ordered = order_pending_script_entries(
        vec![entry(7, right), entry(7, independent), entry(7, left)],
        &requirements,
    );

    assert_eq!(names(&ordered.entries), [independent]);
    assert_eq!(ordered.failures.len(), 1);
    assert_eq!(names(&ordered.failures[0].entries), [left, right]);
}
