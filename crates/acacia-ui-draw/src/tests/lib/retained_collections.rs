use super::*;
use crate::test_support::retained_collections::*;
use acacia_ui_api::UiCollectionId;
use acacia_ui_mount::test_support::{Work, take};
use {acacia_ui_mount::UiCollectionChange, acacia_ui_mount::UiCollectionRecord};

#[path = "retained_collections/cache.rs"]
mod cache;
#[path = "retained_collections/dependencies.rs"]
mod dependencies;
#[path = "retained_collections/reader_inputs.rs"]
mod reader_inputs;
#[path = "retained_collections/revisions.rs"]
mod revisions;

#[test]
fn retained_collections_warmed_stream_allocates_no_layout_nodes_or_scaffolds() {
    let (mut world, entity) = fixture(600);
    let nodes = canvas(&world, entity).node_count();
    for oldest in 0..4 {
        replace_oldest(&mut world, entity, oldest, 600);
        settle(&mut world);
    }
    let work = take();
    assert_eq!(canvas(&world, entity).node_count(), nodes);
    let allocations = work
        .iter()
        .filter(|work| matches!(work, Work::LayoutNode(_)))
        .count();
    let scaffolds = work
        .iter()
        .filter(|work| matches!(work, Work::Scaffold))
        .count();
    assert_eq!(
        (allocations, scaffolds),
        (0, 0),
        "retired keys must reuse their warmed template copies and layout ownership"
    );
}

#[test]
fn retained_collections_settle_structural_damage_once_after_ordered_writes() {
    let (mut world, entity) = fixture(600);
    let kept = item(&canvas(&world, entity), 599);
    let retired = item(&canvas(&world, entity), 0);
    for oldest in 0..4 {
        replace_oldest(&mut world, entity, oldest, 600);
        let state = canvas(&world, entity);
        assert!(state.resolve(kept).is_ok());
        assert_eq!(
            state.resolve(retired),
            Err(acacia_ui_mount::UiHandleRefusal::Stale)
        );
        assert!(state.resolve(item(&state, oldest + 600)).is_ok());
    }
    let immediate = take();
    settle(&mut world);
    let settled = take();
    assert_eq!(
        immediate
            .iter()
            .filter(|work| matches!(work, Work::Structure(_)))
            .count(),
        0,
        "writes change logical identity immediately; physical topology settles at the frame boundary"
    );
    assert_eq!(
        settled
            .iter()
            .filter(|work| matches!(work, Work::Structure(_)))
            .count(),
        1
    );
    assert_eq!(
        settled
            .iter()
            .filter(|work| matches!(work, Work::Children(_)))
            .count(),
        1,
        "the four chart edits patch one final child list"
    );
}

#[test]
fn retained_collections_chart_updates_leave_unrelated_text_and_damage_alone() {
    let (mut world, entity) = fixture(600);
    let chart = node_index(&world, entity, "#chart");
    let hierarchy = node_index(&world, entity, "#hierarchy");
    let inspector = node_index(&world, entity, "#inspector");
    let unrelated: Vec<_> = [hierarchy, inspector]
        .into_iter()
        .flat_map(|root| {
            let state = canvas(&world, entity);
            std::iter::once(root)
                .chain(state.view().children(root).iter().copied())
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        canvas(&world, entity).shaped_text.len() >= 2,
        "warm the actual font/shaping path"
    );
    replace_oldest(&mut world, entity, 0, 600);
    settle(&mut world);
    let work = take();
    let shapes = work
        .iter()
        .filter(|work| matches!(work, Work::Shape(_)))
        .count();
    assert_eq!(
        shapes, 0,
        "a chart without text must not reshape hierarchy or inspector text"
    );
    for work in &work {
        match *work {
            Work::Style(node) | Work::Layout(node) => assert!(
                !unrelated.contains(&node),
                "chart damage must not reach unrelated panel node {node}: {work:?}"
            ),
            _ => {}
        }
    }
    let styled: Vec<_> = work
        .iter()
        .filter_map(|work| match *work {
            Work::Style(node) => Some(node),
            _ => None,
        })
        .collect();
    assert!(
        styled.len() <= 601,
        "only copies and structural dependency readers restyle"
    );
    let ancestors = {
        let state = canvas(&world, entity);
        let mut result = vec![chart];
        while let Some(parent) = state.view().parent(*result.last().unwrap()) {
            result.push(parent);
        }
        result
    };
    for work in &work {
        if let Work::Layout(node) = *work {
            assert!(
                ancestors.contains(&node)
                    || canvas(&world, entity).view().parent(node) == Some(chart),
                "layout damage follows changed copies and their ancestors"
            );
        }
    }
}
