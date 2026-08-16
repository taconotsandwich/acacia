//! Dock-side panel policy: placement regions, role sizing floors, tab labels and
//! the factory layout.
//!
//! Panel identity and metadata -- ids, titles, short titles, roles, home regions,
//! closability and package ownership -- live in [`acacia_editor::panels`]. This
//! module only derives dock and Slint behavior from that registry; it does not
//! restate any of it.

use acacia_editor::panels::{self, PanelAvailability, PanelDescriptor, PanelRegion, PanelRole};

use super::model::{DockChild, DockNode, DockTree, Orientation};

/// A coarse home region, used to place a panel when it is opened from the Window
/// menu without an explicit drop target. Wider than the registry's
/// [`PanelRegion`]: managed (project-declared) windows may ask to land at the
/// top, which no built-in panel does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Left,
    Top,
    Center,
    Right,
    Bottom,
}

impl From<PanelRegion> for Region {
    fn from(region: PanelRegion) -> Self {
        match region {
            PanelRegion::Left => Region::Left,
            PanelRegion::Center => Region::Center,
            PanelRegion::Right => Region::Right,
            PanelRegion::Bottom => Region::Bottom,
        }
    }
}

/// The registered panels this project can show, in registry (Window menu) order.
pub fn descriptors_for_availability(
    availability: &PanelAvailability,
) -> Vec<&'static PanelDescriptor> {
    panels::PANELS
        .iter()
        .filter(|descriptor| availability.contains(descriptor.id))
        .collect()
}

/// Display title for a panel id, falling back to the id itself.
pub fn title_for(id: &str) -> &str {
    panels::descriptor(id)
        .map(|descriptor| descriptor.title)
        .unwrap_or(id)
}

/// Short label for cramped dock tabs. Full titles are still used in tooltips and
/// menus; this only keeps tab strips readable when a tiled window is narrow.
pub fn short_title_for(id: &str) -> &str {
    panels::descriptor(id)
        .map(|descriptor| descriptor.short_title)
        .unwrap_or(id)
}

/// Whether `id` is a registered panel. `PanelBody` carries one dispatch arm per
/// registered panel and cannot query the registry from Slint, so this is what
/// decides between a real panel body and the id-only placeholder: a
/// project-declared panel, or a panel id left over in a persisted layout, has no
/// component of its own.
pub fn is_registered_panel(id: &str) -> bool {
    panels::descriptor(id).is_some()
}

#[cfg(test)]
pub fn role_for(id: &str) -> Option<PanelRole> {
    panels::descriptor(id).map(|descriptor| descriptor.role)
}

pub fn role_for_region(region: Region) -> PanelRole {
    match region {
        Region::Left => PanelRole::Structure,
        Region::Top | Region::Bottom => PanelRole::Tool,
        Region::Center => PanelRole::Render,
        Region::Right => PanelRole::Inspector,
    }
}

pub fn role_min_width(role: PanelRole) -> f32 {
    match role {
        PanelRole::Structure => 200.0,
        PanelRole::Render => 320.0,
        PanelRole::Tool => 300.0,
        PanelRole::Inspector => 260.0,
    }
}

pub fn role_min_height(role: PanelRole) -> f32 {
    match role {
        PanelRole::Structure => 160.0,
        PanelRole::Render => 260.0,
        PanelRole::Tool => 220.0,
        PanelRole::Inspector => 180.0,
    }
}

fn child(weight: f32, node: DockNode) -> DockChild {
    DockChild { weight, node }
}

/// Panels pinned to the front of their region's factory tab strip. Tab order
/// otherwise follows registry order, which lists Graph after Game View; the
/// factory layout instead tabs Graph directly after the Viewport.
const LEADING_TABS: &[&str] = &[panels::VIEWPORT, panels::GRAPH];

/// The available panels whose home is `region`, as one tab leaf.
fn region_leaf(availability: &PanelAvailability, region: PanelRegion) -> Option<DockNode> {
    let mut tabs: Vec<&'static str> = panels::PANELS
        .iter()
        .filter(|descriptor| descriptor.region == region && availability.contains(descriptor.id))
        .map(|descriptor| descriptor.id)
        .collect();
    tabs.sort_by_key(|id| {
        LEADING_TABS
            .iter()
            .position(|leading| leading == id)
            .unwrap_or(LEADING_TABS.len())
    });
    if tabs.is_empty() {
        None
    } else {
        Some(DockNode::leaf_tabs(
            tabs.into_iter().map(str::to_string).collect(),
        ))
    }
}

fn horizontal_root(children: Vec<DockChild>) -> DockTree {
    if children.len() == 1 {
        DockTree::new(children.into_iter().next().unwrap().node)
    } else {
        DockTree::new(DockNode::Split {
            orientation: Orientation::Horizontal,
            children,
        })
    }
}

/// The factory layout: the left-home panels stacked on the left, the center-home
/// render panels over the bottom-home tool panels in the middle, and the
/// right-home Inspector on the right.
pub fn default_tree() -> DockTree {
    default_tree_for_availability(&PanelAvailability::all())
}

pub fn default_tree_for_availability(availability: &PanelAvailability) -> DockTree {
    let left = region_leaf(availability, PanelRegion::Left);
    let render = region_leaf(availability, PanelRegion::Center);
    let tools = region_leaf(availability, PanelRegion::Bottom);
    let right = region_leaf(availability, PanelRegion::Right);

    let center = match (render, tools) {
        (Some(render), Some(tools)) => Some(DockNode::Split {
            orientation: Orientation::Vertical,
            children: vec![child(0.68, render), child(0.32, tools)],
        }),
        (Some(render), None) => Some(render),
        (None, Some(tools)) => Some(tools),
        (None, None) => None,
    };

    let mut children = Vec::new();
    if let Some(left) = left {
        children.push(child(0.18, left));
    }
    if let Some(center) = center {
        children.push(child(0.58, center));
    }
    if let Some(right) = right {
        children.push(child(0.24, right));
    }
    horizontal_root(children)
}

#[cfg(test)]
mod tests {
    use acacia_editor::panels::{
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
        let packages =
            acacia_engine_packages::resolve_engine_packages(["acacia-rendering"]).unwrap();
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
}
