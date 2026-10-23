use crate::panels::{
    PanelOwner, ANIMATION, ASSETS, ASSET_PREVIEW, ASSET_STRUCTURE, BUILD, DEBUGGER, GAME_VIEW,
    GRAPH, INSPECTOR, PROFILER, TIMELINE, VIEWPORT, WORLD_HIERARCHY,
};

use super::*;

#[test]
fn default_tree_mounts_every_registered_panel() {
    let tree = default_tree();
    let mut mounted = tree.mounted_panels();
    mounted.sort();
    let mut known: Vec<String> = panels::PANELS
        .iter()
        .map(|descriptor| descriptor.id.to_string())
        .collect();
    known.sort();
    assert_eq!(mounted, known);
}

#[test]
fn package_aware_default_tree_mounts_only_available_panels() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering"]).unwrap();
    let availability = PanelAvailability::for_packages(&packages);
    let tree = default_tree_for_availability(&availability);
    let mounted = tree.mounted_panels();

    assert!(mounted.contains(&VIEWPORT.to_string()));
    assert!(mounted.contains(&GAME_VIEW.to_string()));
    assert!(mounted.contains(&DEBUGGER.to_string()));
    assert!(mounted.contains(&PROFILER.to_string()));
    assert!(!mounted.contains(&TIMELINE.to_string()));
    assert!(!mounted.contains(&ANIMATION.to_string()));
    assert!(!mounted.contains(&BUILD.to_string()));
}

#[test]
fn render_panels_are_unavailable_without_render_package() {
    let packages =
        acacia_engine_packages::resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    let availability = PanelAvailability::for_packages(&packages);
    let tree = default_tree_for_availability(&availability);
    let mounted = tree.mounted_panels();

    assert!(!mounted.contains(&VIEWPORT.to_string()));
    assert!(!mounted.contains(&ASSET_PREVIEW.to_string()));
    assert!(!mounted.contains(&GAME_VIEW.to_string()));
    assert!(!mounted.contains(&GRAPH.to_string()));
    assert!(mounted.contains(&DEBUGGER.to_string()));
    assert!(mounted.contains(&PROFILER.to_string()));
    assert!(mounted.contains(&WORLD_HIERARCHY.to_string()));
    assert!(mounted.contains(&INSPECTOR.to_string()));
    assert!(mounted.contains(&panels::TASKS.to_string()));
}

#[test]
fn default_tree_stacks_authoring_structure_tabs_on_the_left() {
    let tree = default_tree();
    let DockNode::Split {
        orientation,
        children,
    } = &tree.root
    else {
        panic!("default layout root must be a split");
    };
    assert_eq!(*orientation, Orientation::Horizontal);
    let DockNode::Leaf { tabs, selected } = &children[0].node else {
        panic!("left default layout child must be an authoring tab leaf");
    };
    assert_eq!(
        tabs,
        &vec![WORLD_HIERARCHY.to_string(), ASSET_STRUCTURE.to_string()]
    );
    assert_eq!(*selected, 0, "World Hierarchy is the first authoring view");
}

#[test]
fn graph_is_a_package_owned_render_panel() {
    let descriptor = panels::descriptor(GRAPH).expect("Graph descriptor");
    assert_eq!(descriptor.title, "Graph");
    assert_eq!(descriptor.role, PanelRole::Render);
    assert_eq!(Region::from(descriptor.region), Region::Center);
    assert_eq!(descriptor.owner, PanelOwner::ProjectPackage("acacia-graph"));

    let tree = default_tree();
    assert!(tree.is_mounted(GRAPH));
}

#[test]
fn graph_panel_availability_follows_the_graph_package() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-graph"]).unwrap();
    let availability = PanelAvailability::for_packages(&packages);
    assert!(availability.contains(GRAPH));

    let without_graph = acacia_engine_packages::resolve_engine_packages(["acacia-ui"]).unwrap();
    let availability = PanelAvailability::for_packages(&without_graph);
    assert!(!availability.contains(GRAPH));
}

#[test]
fn default_tree_keeps_timeline_bottom_and_inspector_right() {
    let tree = default_tree();
    let DockNode::Split { children, .. } = &tree.root else {
        panic!("default layout root must be a split");
    };
    let DockNode::Split {
        children: center_children,
        ..
    } = &children[1].node
    else {
        panic!("center default layout child must be a vertical split");
    };
    let DockNode::Leaf {
        tabs: bottom_tabs, ..
    } = &center_children[1].node
    else {
        panic!("bottom default layout child must be a tab leaf");
    };
    assert_eq!(
        bottom_tabs,
        &vec![
            ASSETS.to_string(),
            panels::LOG.to_string(),
            DEBUGGER.to_string(),
            panels::INPUT_DEBUGGER.to_string(),
            PROFILER.to_string(),
            TIMELINE.to_string(),
            ANIMATION.to_string(),
            BUILD.to_string(),
            panels::TASKS.to_string(),
        ],
        "the bottom tool stack keeps registry order, Timeline included and Inspector out"
    );

    let DockNode::Leaf {
        tabs: right_tabs, ..
    } = &children[2].node
    else {
        panic!("right default layout child must be the Inspector leaf");
    };
    assert_eq!(right_tabs, &vec![INSPECTOR.to_string()]);
}

#[test]
fn default_tree_is_already_normalized() {
    let mut tree = default_tree();
    let before = tree.clone();
    tree.normalize();
    assert_eq!(tree, before, "default layout must be a normal-form tree");
}

#[test]
fn descriptor_lookup_and_titles() {
    assert_eq!(title_for(WORLD_HIERARCHY), "World Hierarchy");
    assert_eq!(title_for(ASSET_STRUCTURE), "Asset Structure");
    assert_eq!(title_for(ASSET_PREVIEW), "Asset Preview");
    assert_eq!(title_for("nope"), "nope");
    assert_eq!(short_title_for(WORLD_HIERARCHY), "World");
    assert_eq!(short_title_for(ASSET_STRUCTURE), "Struct");
    assert_eq!(short_title_for(INSPECTOR), "Inspect");
    assert_eq!(short_title_for("nope"), "nope");
    assert!(panels::descriptor(VIEWPORT).is_some());
    assert!(panels::descriptor(ASSET_PREVIEW).is_some());
    assert!(panels::descriptor("nope").is_none());
    assert!(!panels::descriptor(VIEWPORT).unwrap().closable);
    assert!(panels::descriptor(INSPECTOR).unwrap().closable);
}

#[test]
fn debugger_and_profiler_are_editor_owned_panels() {
    assert_eq!(
        panels::descriptor(DEBUGGER).unwrap().owner,
        PanelOwner::Editor
    );
    assert_eq!(
        panels::descriptor(PROFILER).unwrap().owner,
        PanelOwner::Editor
    );
    assert_eq!(
        panels::descriptor(VIEWPORT).unwrap().owner,
        PanelOwner::ProjectPackage("acacia-rendering")
    );
    assert_eq!(
        panels::descriptor(GAME_VIEW).unwrap().owner,
        PanelOwner::ProjectPackage("acacia-rendering")
    );
    assert_eq!(
        panels::descriptor(ASSET_PREVIEW).unwrap().owner,
        PanelOwner::ProjectPackage("acacia-rendering")
    );
}
