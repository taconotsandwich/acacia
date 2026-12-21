use super::*;
use crate::test_support::retained_collections::*;
use acacia_ui_api::UICollectionId;
use acacia_ui_mount::test_support::{Work, take};
use {acacia_ui_mount::UICollectionChange, acacia_ui_mount::UICollectionRecord};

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
    let nodes = canvas(&world, entity).node_count(&world);
    let mut spawned = Vec::new();
    for oldest in 0..4 {
        replace_oldest(&mut world, entity, oldest, 600);
        let fresh = {
            let state = canvas(&world, entity);
            state.resolve(&world, item(&world, &state, oldest + 600)).unwrap()
        };
        spawned.push(fresh);
        settle(&mut world);
    }
    let work = take();
    assert_eq!(canvas(&world, entity).node_count(&world), nodes);
    let allocated: Vec<Entity> = work
        .iter()
        .filter_map(|work| match *work {
            Work::LayoutNode(node) => Some(node),
            _ => None,
        })
        .collect();
    let scaffolds = work.iter().filter(|work| matches!(work, Work::Scaffold)).count();
    assert_eq!(
        allocated, spawned,
        "only newly spawned row entities allocate layout nodes; surviving rows keep theirs"
    );
    assert_eq!(scaffolds, 0, "streaming updates must not rebuild the layout scaffold");
}

#[test]
fn retained_collections_settle_structural_damage_once_after_ordered_writes() {
    let (mut world, entity) = fixture(600);
    let kept = item(&world, &canvas(&world, entity), 599);
    let retired = item(&world, &canvas(&world, entity), 0);
    for oldest in 0..4 {
        replace_oldest(&mut world, entity, oldest, 600);
        let state = canvas(&world, entity);
        assert!(state.resolve(&world, kept).is_ok());
        assert_eq!(
            state.resolve(&world, retired),
            Err(acacia_ui_mount::UIHandleRefusal::Stale)
        );
        assert!(state.resolve(&world, item(&world, &state, oldest + 600)).is_ok());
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
        settled.iter().filter(|work| matches!(work, Work::Structure(_))).count(),
        1
    );
    assert_eq!(
        settled.iter().filter(|work| matches!(work, Work::Children(_))).count(),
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
    let unrelated: Vec<_> = {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let tree = views.tree(&state);
        [hierarchy, inspector]
            .into_iter()
            .flat_map(|root| std::iter::once(root).chain(tree.children(root).iter().copied()))
            .collect()
    };
    let shaped_count = {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let tree = views.tree(&state);
        tree.pre_order().filter(|&n| tree.shaped_text(n).is_some()).count()
    };
    assert!(shaped_count >= 2, "warm the actual font/shaping path");
    replace_oldest(&mut world, entity, 0, 600);
    settle(&mut world);
    let work = take();
    let shapes = work.iter().filter(|work| matches!(work, Work::Shape(_))).count();
    assert_eq!(
        shapes, 0,
        "a chart without text must not reshape hierarchy or inspector text"
    );
    for work in &work {
        match *work {
            Work::Style(node) | Work::Layout(node) => assert!(
                !unrelated.contains(&node),
                "chart damage must not reach unrelated panel node {node:?}: {work:?}"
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
        let views = UIWorldViews::new(&world);
        let tree = views.tree(&state);
        let mut result = vec![chart];
        while let Some(parent) = tree.parent(*result.last().unwrap()) {
            result.push(parent);
        }
        result
    };
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let tree = views.tree(&state);
    for work in &work {
        if let Work::Layout(node) = *work {
            assert!(
                ancestors.contains(&node) || tree.parent(node) == Some(chart),
                "layout damage follows changed copies and their ancestors"
            );
        }
    }
}
