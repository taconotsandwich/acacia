//! The panel registry: the finite, known set of editor panels and the default
//! dock layout. Panel ids are stable string keys shared by the dock tree, the
//! Slint content dispatch (`PanelBody`), the sink table, and persistence.

use std::collections::BTreeSet;

use acacia_engine_packages::{ResolvedEnginePackages, PLATFORM_BUILD_PACKAGE};

use super::model::{DockChild, DockNode, DockTree, Orientation};

pub const WORLD_HIERARCHY: &str = "world-hierarchy";
pub const ASSET_STRUCTURE: &str = "asset-structure";
pub const VIEWPORT: &str = "viewport";
pub const ASSET_PREVIEW: &str = "asset-preview";
pub const GAME_VIEW: &str = "game-view";
/// Editor/build Graph authoring surface. The source model remains package-owned
/// and editor-only; this panel is only the projection/manipulation host.
pub const GRAPH: &str = "graph";
pub const INSPECTOR: &str = "inspector";
pub const ASSETS: &str = "assets";
pub const LOG: &str = "log";
pub const DEBUGGER: &str = "debugger";
pub const PROFILER: &str = "profiler";
pub const TIMELINE: &str = "timeline";
pub const ANIMATION: &str = "animation";
pub const BUILD: &str = "build";
pub const TASKS: &str = "tasks";

/// A coarse home region, used to place a panel when it is opened from the Window
/// menu without an explicit drop target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Left,
    Top,
    Center,
    Right,
    Bottom,
}

/// The functional class of a dock panel. Only same-role panels may share a tab
/// leaf in the current v1 dock model.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelRole {
    Structure,
    Render,
    Tool,
    Inspector,
}

/// Which layer owns a built-in panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelOwner {
    /// Editor shell UI, available for every project the editor can open.
    Editor,
    /// Project package feature, available only when the opened project resolves
    /// the package id.
    ProjectPackage(&'static str),
}

/// Static metadata for one panel kind.
pub struct PanelDescriptor {
    pub id: &'static str,
    pub title: &'static str,
    /// Whether the user may close the panel (the viewport is permanent).
    pub closable: bool,
    /// Which leaf role this panel can tab with.
    pub role: PanelRole,
    /// Where the panel lands when opened without a drop target.
    pub default_region: Region,
    /// The editor or project package layer that owns this panel.
    pub owner: PanelOwner,
}

const DESCRIPTORS: &[PanelDescriptor] = &[
    PanelDescriptor {
        id: WORLD_HIERARCHY,
        title: "World Hierarchy",
        closable: true,
        role: PanelRole::Structure,
        default_region: Region::Left,
        owner: PanelOwner::Editor,
    },
    PanelDescriptor {
        id: ASSET_STRUCTURE,
        title: "Asset Structure",
        closable: true,
        role: PanelRole::Structure,
        default_region: Region::Left,
        owner: PanelOwner::Editor,
    },
    PanelDescriptor {
        id: VIEWPORT,
        title: "Viewport",
        closable: false,
        role: PanelRole::Render,
        default_region: Region::Center,
        owner: PanelOwner::ProjectPackage("acacia-render"),
    },
    PanelDescriptor {
        id: ASSET_PREVIEW,
        title: "Asset Preview",
        closable: true,
        role: PanelRole::Render,
        default_region: Region::Center,
        owner: PanelOwner::ProjectPackage("acacia-render"),
    },
    PanelDescriptor {
        id: GAME_VIEW,
        title: "Game View",
        closable: true,
        role: PanelRole::Render,
        default_region: Region::Center,
        owner: PanelOwner::ProjectPackage("acacia-render"),
    },
    PanelDescriptor {
        id: GRAPH,
        title: "Graph",
        closable: true,
        role: PanelRole::Render,
        default_region: Region::Center,
        owner: PanelOwner::ProjectPackage("acacia-graph"),
    },
    PanelDescriptor {
        id: INSPECTOR,
        title: "Inspector",
        closable: true,
        role: PanelRole::Inspector,
        default_region: Region::Right,
        owner: PanelOwner::Editor,
    },
    PanelDescriptor {
        id: ASSETS,
        title: "Assets",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
        owner: PanelOwner::Editor,
    },
    PanelDescriptor {
        id: LOG,
        title: "Log",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
        owner: PanelOwner::Editor,
    },
    PanelDescriptor {
        id: DEBUGGER,
        title: "Debugger",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
        owner: PanelOwner::Editor,
    },
    PanelDescriptor {
        id: PROFILER,
        title: "Profiler",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
        owner: PanelOwner::Editor,
    },
    PanelDescriptor {
        id: TIMELINE,
        title: "Timeline",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
        owner: PanelOwner::ProjectPackage("acacia-timeline"),
    },
    PanelDescriptor {
        id: ANIMATION,
        title: "Animation",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
        owner: PanelOwner::ProjectPackage("acacia-animation"),
    },
    PanelDescriptor {
        id: BUILD,
        title: "Build",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
        owner: PanelOwner::ProjectPackage(PLATFORM_BUILD_PACKAGE),
    },
    PanelDescriptor {
        id: TASKS,
        title: "Tasks",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
        owner: PanelOwner::Editor,
    },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelAvailability {
    ids: BTreeSet<String>,
}

impl PanelAvailability {
    pub fn all() -> Self {
        Self {
            ids: DESCRIPTORS
                .iter()
                .map(|descriptor| descriptor.id.to_string())
                .collect(),
        }
    }

    pub fn for_packages(packages: &ResolvedEnginePackages) -> Self {
        Self {
            ids: DESCRIPTORS
                .iter()
                .filter(|descriptor| match descriptor.owner {
                    PanelOwner::Editor => true,
                    PanelOwner::ProjectPackage(package) => packages.contains(package),
                })
                .map(|descriptor| descriptor.id.to_string())
                .collect(),
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    pub fn descriptor_ids(&self) -> impl Iterator<Item = &str> {
        self.ids.iter().map(String::as_str)
    }
}

/// Every registered panel descriptor, in menu order.
#[cfg(test)]
pub fn descriptors() -> &'static [PanelDescriptor] {
    DESCRIPTORS
}

pub fn descriptors_for_availability(
    availability: &PanelAvailability,
) -> Vec<&'static PanelDescriptor> {
    DESCRIPTORS
        .iter()
        .filter(|descriptor| availability.contains(descriptor.id))
        .collect()
}

/// Look up a descriptor by id.
pub fn descriptor(id: &str) -> Option<&'static PanelDescriptor> {
    DESCRIPTORS.iter().find(|d| d.id == id)
}

/// True when `id` names a registered panel.
pub fn is_known(id: &str) -> bool {
    descriptor(id).is_some()
}

/// Display title for a panel id, falling back to the id itself.
pub fn title_for(id: &str) -> &str {
    descriptor(id).map(|d| d.title).unwrap_or(id)
}

/// Short label for cramped dock tabs. Full titles are still used in tooltips and
/// menus; this only keeps tab strips readable when a tiled window is narrow.
pub fn short_title_for(id: &str) -> &str {
    match id {
        WORLD_HIERARCHY => "World",
        ASSET_STRUCTURE => "Struct",
        VIEWPORT => "View",
        ASSET_PREVIEW => "Preview",
        GAME_VIEW => "Game",
        GRAPH => "Graph",
        INSPECTOR => "Inspect",
        ASSETS => "Assets",
        LOG => "Log",
        DEBUGGER => "Debug",
        PROFILER => "Prof",
        TIMELINE => "Time",
        ANIMATION => "Anim",
        BUILD => "Build",
        TASKS => "Tasks",
        _ => title_for(id),
    }
}

#[cfg(test)]
pub fn role_for(id: &str) -> Option<PanelRole> {
    descriptor(id).map(|d| d.role)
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

fn leaf_for_available_tabs(availability: &PanelAvailability, tabs: &[&str]) -> Option<DockNode> {
    let tabs: Vec<String> = tabs
        .iter()
        .copied()
        .filter(|id| availability.contains(id))
        .map(str::to_string)
        .collect();
    if tabs.is_empty() {
        None
    } else {
        Some(DockNode::leaf_tabs(tabs))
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

/// The factory layout: world and asset structure on the left, Viewport/Asset
/// Preview/Game View over Assets/Log/Debugger/Profiler/Timeline/Animation/Build/
/// Tasks in the center, Inspector on the right.
pub fn default_tree() -> DockTree {
    default_tree_for_availability(&PanelAvailability::all())
}

pub fn default_tree_for_availability(availability: &PanelAvailability) -> DockTree {
    let left = leaf_for_available_tabs(availability, &[WORLD_HIERARCHY, ASSET_STRUCTURE]);
    let render =
        leaf_for_available_tabs(availability, &[VIEWPORT, GRAPH, ASSET_PREVIEW, GAME_VIEW]);
    let tools = leaf_for_available_tabs(
        availability,
        &[
            ASSETS, LOG, DEBUGGER, PROFILER, TIMELINE, ANIMATION, BUILD, TASKS,
        ],
    );
    let right = leaf_for_available_tabs(availability, &[INSPECTOR]);

    let center = match (render, tools) {
        (Some(render), Some(tools)) => Some(DockNode::Split {
            orientation: Orientation::Vertical,
            children: vec![child(0.60, render), child(0.40, tools)],
        }),
        (Some(render), None) => Some(render),
        (None, Some(tools)) => Some(tools),
        (None, None) => None,
    };

    let mut children = Vec::new();
    if let Some(left) = left {
        children.push(child(0.24, left));
    }
    if let Some(center) = center {
        children.push(child(0.50, center));
    }
    if let Some(right) = right {
        children.push(child(0.26, right));
    }
    horizontal_root(children)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_tree_mounts_every_registered_panel() {
        let tree = default_tree();
        let mut mounted = tree.mounted_panels();
        mounted.sort();
        let mut known: Vec<String> = descriptors().iter().map(|d| d.id.to_string()).collect();
        known.sort();
        assert_eq!(mounted, known);
    }

    #[test]
    fn package_aware_default_tree_mounts_only_available_panels() {
        let packages = acacia_engine_packages::resolve_engine_packages(["acacia-render"]).unwrap();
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
        assert!(mounted.contains(&TASKS.to_string()));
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
        let descriptor = descriptor(GRAPH).expect("Graph descriptor");
        assert_eq!(descriptor.title, "Graph");
        assert_eq!(descriptor.role, PanelRole::Render);
        assert_eq!(descriptor.default_region, Region::Center);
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
        assert!(
            bottom_tabs.contains(&TIMELINE.to_string()),
            "Timeline must default to the bottom tool stack"
        );
        assert!(
            !bottom_tabs.contains(&INSPECTOR.to_string()),
            "Inspector must not default to the bottom tool stack"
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
        assert!(is_known(VIEWPORT));
        assert!(is_known(ASSET_PREVIEW));
        assert!(!is_known("nope"));
        assert!(!descriptor(VIEWPORT).unwrap().closable);
        assert!(descriptor(INSPECTOR).unwrap().closable);
    }

    #[test]
    fn debugger_and_profiler_are_editor_owned_panels() {
        assert_eq!(descriptor(DEBUGGER).unwrap().owner, PanelOwner::Editor);
        assert_eq!(descriptor(PROFILER).unwrap().owner, PanelOwner::Editor);
        assert_eq!(
            descriptor(VIEWPORT).unwrap().owner,
            PanelOwner::ProjectPackage("acacia-render")
        );
        assert_eq!(
            descriptor(GAME_VIEW).unwrap().owner,
            PanelOwner::ProjectPackage("acacia-render")
        );
        assert_eq!(
            descriptor(ASSET_PREVIEW).unwrap().owner,
            PanelOwner::ProjectPackage("acacia-render")
        );
    }
}
