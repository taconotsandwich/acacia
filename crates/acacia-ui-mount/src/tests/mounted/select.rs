//! A selector source is parsed once per instance, however often it is asked.

use acacia_benchmark_support::allocations_during;

use super::*;
use crate::mounted::select::SELECTOR_CACHE_CAPACITY;

const LIST: &str = r#"<!DOCTYPE html><html><body><div id="list">
    <span id="first" class="row">one</span>
    <label class="row note">two</label>
    <span id="last" class="row">three</span>
    </div></body></html>"#;

fn mount() -> (World, MountedUIInstance) {
    let mut world = World::new();
    let canvas = world.spawn();
    let state = MountedUIInstance::mount(&mut world, canvas, Arc::new(crate::test_support::document(LIST)), None);
    (world, state)
}

#[test]
fn a_selector_asked_again_is_read_back_without_parsing() {
    let (world, state) = mount();
    let root = state.root();
    let first = node(&world, &state, "first");
    assert_eq!(state.find_local_selector(&world, root, "span.row"), Some(first));

    let views = UIWorldViews::new(&world);
    let tree = views.tree(&state);
    let (found, allocations) = allocations_during(|| {
        let selectors = state.selectors.parse("span.row")?;
        state
            .authored_nodes
            .iter()
            .copied()
            .find(|&n| tree.is_element(n) && selectors.iter().any(|s| s.matches_in(&tree, n, root)))
    });
    assert_eq!(found, Some(first));
    assert_eq!(allocations, 0, "a cached selector is neither parsed nor copied");
    assert!(Arc::ptr_eq(
        &state.selectors.parse("span.row").unwrap(),
        &state.selectors.parse("span.row").unwrap()
    ));
}

#[test]
fn a_source_that_does_not_parse_is_remembered_and_finds_nothing() {
    let (world, state) = mount();
    let root = state.root();
    assert_eq!(state.find_local_selector(&world, root, "span["), None);
    assert_eq!(state.find_all_selector(&world, "span["), None);

    let (found, allocations) = allocations_during(|| state.find_all_selector(&world, "span["));
    assert_eq!(found, None);
    assert_eq!(allocations, 0, "a refusal is read back, not parsed again");
}

#[test]
fn every_authored_match_is_found_in_document_order() {
    let (world, state) = mount();
    let rows = ["first", "last"].map(|id| node(&world, &state, id));
    assert_eq!(state.find_all_selector(&world, "span.row"), Some(rows.to_vec()));
    let note = state.find_local_selector(&world, state.root(), ".note").unwrap();
    assert_eq!(
        state.find_all_selector(&world, "#last, .note, #first"),
        Some(vec![rows[0], note, rows[1]]),
        "a selector list answers in document order, not in the order it lists"
    );
    assert_eq!(
        state.find_all_selector(&world, ":scope > body > #list"),
        Some(vec![node(&world, &state, "list")])
    );
    assert_eq!(state.find_all_selector(&world, ".absent"), Some(Vec::new()));
}

#[test]
fn a_full_cache_starts_over_instead_of_growing() {
    let (_world, state) = mount();
    let kept = state.selectors.parse(".kept").unwrap();
    for index in 1..SELECTOR_CACHE_CAPACITY {
        state.selectors.parse(&format!(".row-{index}"));
    }
    assert!(Arc::ptr_eq(&kept, &state.selectors.parse(".kept").unwrap()));

    state.selectors.parse("span[");
    assert!(
        !Arc::ptr_eq(&kept, &state.selectors.parse(".kept").unwrap()),
        "a refusal takes an entry too, and the one that overflowed the cache cleared it"
    );
}
