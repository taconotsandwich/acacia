use std::collections::BTreeSet;

use acacia_engine_packages::{ResolvedEnginePackages, PLATFORM_BUILD_PACKAGE};
use thiserror::Error;

use crate::session::EditorRefreshHint;

pub const WORLD_HIERARCHY: &str = "world-hierarchy";
pub const ASSET_STRUCTURE: &str = "asset-structure";
pub const VIEWPORT: &str = "viewport";
pub const ASSET_PREVIEW: &str = "asset-preview";
pub const GAME_VIEW: &str = "game-view";
pub const GRAPH: &str = "graph";
pub const INSPECTOR: &str = "inspector";
pub const ASSETS: &str = "assets";
pub const LOG: &str = "log";
pub const DEBUGGER: &str = "debugger";
pub const INPUT_DEBUGGER: &str = "input-debugger";
pub const PROFILER: &str = "profiler";
pub const TIMELINE: &str = "timeline";
pub const ANIMATION: &str = "animation";
pub const BUILD: &str = "build";
pub const TASKS: &str = "tasks";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelRegion {
    Left,
    Center,
    Right,
    Bottom,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelRole {
    Structure,
    Render,
    Inspector,
    Tool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelOwner {
    Editor,
    ProjectPackage(&'static str),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelDescriptor {
    pub id: &'static str,
    pub title: &'static str,
    pub short_title: &'static str,
    pub role: PanelRole,
    pub region: PanelRegion,
    pub closable: bool,
    pub owner: PanelOwner,
    pub refresh: &'static [EditorRefreshHint],
}

pub static PANELS: &[PanelDescriptor] = &[
    PanelDescriptor {
        id: WORLD_HIERARCHY,
        title: "World Hierarchy",
        short_title: "World",
        role: PanelRole::Structure,
        region: PanelRegion::Left,
        closable: true,
        owner: PanelOwner::Editor,
        refresh: &[EditorRefreshHint::World, EditorRefreshHint::History],
    },
    PanelDescriptor {
        id: ASSET_STRUCTURE,
        title: "Asset Structure",
        short_title: "Struct",
        role: PanelRole::Structure,
        region: PanelRegion::Left,
        closable: true,
        owner: PanelOwner::Editor,
        refresh: &[
            EditorRefreshHint::World,
            EditorRefreshHint::History,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Assets,
        ],
    },
    PanelDescriptor {
        id: VIEWPORT,
        title: "Viewport",
        short_title: "View",
        role: PanelRole::Render,
        region: PanelRegion::Center,
        closable: false,
        owner: PanelOwner::ProjectPackage("acacia-rendering"),
        refresh: &[EditorRefreshHint::World, EditorRefreshHint::Inspector],
    },
    PanelDescriptor {
        id: ASSET_PREVIEW,
        title: "Asset Preview",
        short_title: "Preview",
        role: PanelRole::Render,
        region: PanelRegion::Center,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-rendering"),
        refresh: &[
            EditorRefreshHint::World,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Assets,
        ],
    },
    PanelDescriptor {
        id: GAME_VIEW,
        title: "Game View",
        short_title: "Game",
        role: PanelRole::Render,
        region: PanelRegion::Center,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-rendering"),
        // Deliberately empty: presented outside hint-driven snapshot sync.
        refresh: &[],
    },
    PanelDescriptor {
        id: GRAPH,
        title: "Graph",
        short_title: "Graph",
        role: PanelRole::Render,
        region: PanelRegion::Center,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-graph"),
        // Deliberately empty: presented outside hint-driven snapshot sync.
        refresh: &[],
    },
    PanelDescriptor {
        id: INSPECTOR,
        title: "Inspector",
        short_title: "Inspect",
        role: PanelRole::Inspector,
        region: PanelRegion::Right,
        closable: true,
        owner: PanelOwner::Editor,
        refresh: &[EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
    },
    PanelDescriptor {
        id: ASSETS,
        title: "Assets",
        short_title: "Assets",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        refresh: &[EditorRefreshHint::Assets],
    },
    PanelDescriptor {
        id: LOG,
        title: "Log",
        short_title: "Log",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        refresh: &[EditorRefreshHint::Console],
    },
    PanelDescriptor {
        id: DEBUGGER,
        title: "Debugger",
        short_title: "Debug",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        refresh: &[
            EditorRefreshHint::Console,
            EditorRefreshHint::Project,
            EditorRefreshHint::Jobs,
        ],
    },
    PanelDescriptor {
        id: INPUT_DEBUGGER,
        title: "Input Debugger",
        short_title: "Input",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-input"),
        refresh: &[],
    },
    PanelDescriptor {
        id: PROFILER,
        title: "Profiler",
        short_title: "Prof",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        // Deliberately empty: presented outside hint-driven snapshot sync.
        refresh: &[],
    },
    PanelDescriptor {
        id: TIMELINE,
        title: "Timeline",
        short_title: "Time",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-timeline"),
        refresh: &[EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
    },
    PanelDescriptor {
        id: ANIMATION,
        title: "Animation",
        short_title: "Anim",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-animation3d"),
        refresh: &[EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
    },
    PanelDescriptor {
        id: BUILD,
        title: "Build",
        short_title: "Build",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::ProjectPackage(PLATFORM_BUILD_PACKAGE),
        refresh: &[EditorRefreshHint::Project],
    },
    PanelDescriptor {
        id: TASKS,
        title: "Tasks",
        short_title: "Tasks",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        refresh: &[EditorRefreshHint::Jobs],
    },
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PanelAvailability {
    ids: BTreeSet<String>,
}

impl PanelAvailability {
    pub fn all() -> Self {
        Self {
            ids: PANELS
                .iter()
                .map(|descriptor| descriptor.id.to_string())
                .collect(),
        }
    }

    pub fn for_packages(packages: &ResolvedEnginePackages) -> Self {
        Self {
            ids: PANELS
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

#[derive(Debug, Eq, Error, PartialEq)]
#[error("panel registration mismatch: missing bindings {missing:?}; unknown bindings {unknown:?}")]
pub struct PanelRegistrationError {
    pub missing: Vec<&'static str>,
    pub unknown: Vec<String>,
}

pub fn verify_panel_bindings<I, S>(bound_ids: I) -> Result<(), PanelRegistrationError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let bound_ids: BTreeSet<String> = bound_ids
        .into_iter()
        .map(|id| id.as_ref().to_owned())
        .collect();
    let missing = PANELS
        .iter()
        .filter(|descriptor| !bound_ids.contains(descriptor.id))
        .map(|descriptor| descriptor.id)
        .collect();
    let unknown = bound_ids
        .iter()
        .filter(|id| descriptor(id).is_none())
        .cloned()
        .collect();
    let error = PanelRegistrationError { missing, unknown };

    if error.missing.is_empty() && error.unknown.is_empty() {
        Ok(())
    } else {
        Err(error)
    }
}

pub fn descriptor(id: &str) -> Option<&'static PanelDescriptor> {
    PANELS.iter().find(|descriptor| descriptor.id == id)
}

#[cfg(test)]
#[path = "tests/panels/mod.rs"]
mod tests;
