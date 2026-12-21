use super::*;
use crate::test_support::take_counters;
use std::collections::BTreeMap;

#[test]
fn work_counters_count_each_restyled_node_and_its_selector_matches() {
    let (mut world, entity) = fixture();
    let nodes = canvas(&world, entity).node_count(&world) as u64;

    restyle_all(&mut world, entity);
    let once = take_counters();
    assert_eq!(once.get("ui.style"), Some(&nodes), "{once:?}");
    let matches = once.get("style.match_attempts").copied().unwrap_or(0);
    assert!(matches > 0, "a restyle matches selectors: {once:?}");

    restyle_all(&mut world, entity);
    restyle_all(&mut world, entity);
    let twice = take_counters();
    assert_eq!(
        (twice.get("ui.style"), twice.get("style.match_attempts")),
        (Some(&(2 * nodes)), Some(&(2 * matches))),
        "an extra style pass is counted as exactly one more: {twice:?}"
    );
}

#[test]
fn work_counters_are_empty_for_a_settled_document() {
    let (mut world, _) = fixture();
    settle(&mut world);
    assert_eq!(take_counters(), BTreeMap::new());
}

use crate::test_support::systems::work_counters::{fixture, restyle_all, settle};
