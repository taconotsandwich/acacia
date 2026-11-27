//! Semantic editor scenarios shared by surface-level parity tests.
//!
//! This crate deliberately knows nothing about routes, transports, or wire
//! formats. Each editor surface adapts these operations to its current API, so
//! protocol refactors change an adapter rather than preserving an old contract.

#![forbid(unsafe_code)]

use std::path::Path;

pub const CREATED_NODE_NAME: &str = "Parity Node";
pub const RENAMED_NODE_NAME: &str = "Parity Renamed";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservedNode {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    pub enabled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorldAuthoringObservation {
    pub renamed: bool,
    pub disabled: bool,
    pub top_level: bool,
    pub active_is_created: bool,
    pub selection_is_created_only: bool,
}

impl WorldAuthoringObservation {
    pub const fn expected() -> Self {
        Self {
            renamed: true,
            disabled: true,
            top_level: true,
            active_is_created: true,
            selection_is_created_only: true,
        }
    }
}

pub trait WorldAuthoringDriver {
    type Error;

    fn create_project(&mut self, path: &Path) -> Result<(), Self::Error>;

    fn create_top_level_general_node(&mut self, name: &str) -> Result<String, Self::Error>;

    fn select_node(&mut self, node_id: &str) -> Result<(), Self::Error>;

    fn rename_node(&mut self, node_id: &str, name: &str) -> Result<(), Self::Error>;

    fn set_node_enabled(&mut self, node_id: &str, enabled: bool) -> Result<(), Self::Error>;

    fn node(&mut self, node_id: &str) -> Result<ObservedNode, Self::Error>;

    fn active_node(&mut self) -> Result<Option<String>, Self::Error>;

    fn selected_nodes(&mut self) -> Result<Vec<String>, Self::Error>;
}

pub fn run_world_authoring<D: WorldAuthoringDriver>(
    driver: &mut D,
    project_path: &Path,
) -> Result<WorldAuthoringObservation, D::Error> {
    driver.create_project(project_path)?;
    let created = driver.create_top_level_general_node(CREATED_NODE_NAME)?;
    driver.select_node(&created)?;
    driver.rename_node(&created, RENAMED_NODE_NAME)?;
    driver.set_node_enabled(&created, false)?;

    let node = driver.node(&created)?;
    let active = driver.active_node()?;
    let selected = driver.selected_nodes()?;

    Ok(WorldAuthoringObservation {
        renamed: node.id == created && node.name == RENAMED_NODE_NAME,
        disabled: !node.enabled,
        top_level: node.parent.is_none(),
        active_is_created: active.as_deref() == Some(created.as_str()),
        selection_is_created_only: selected == [created],
    })
}

#[cfg(feature = "import-fixtures")]
pub mod import_registry;
#[cfg(feature = "ui-fixtures")]
pub mod ui_documents;
#[cfg(feature = "world-view")]
pub mod world_view;

#[cfg(feature = "rendering2d-fixtures")]
pub mod rendering2d_fixtures;
#[cfg(feature = "ui-fixtures")]
pub mod ui_fixtures;

pub mod projects;
