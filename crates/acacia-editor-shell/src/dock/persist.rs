//! Per-project dock layout persistence in global user state.
//!
//! The live layout is serialized outside the project tree (the tree structure +
//! split weights + tab order/selection, plus the set of panels that were torn
//! out into their own floating OS windows) and restored on launch.
//! Loading is strict: the file must match the v1 layout shape and panel-home
//! rules. A malformed or semantically invalid file cannot wedge the editor into
//! an unusable window arrangement.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_editor::panels::{self, PanelAvailability};
use acacia_paths::AcaciaPaths;
use serde::{Deserialize, Serialize};

use super::model::{DockNode, DockTree};

const DOCK_LAYOUT_SCHEMA_V1: u32 = 1;

/// The restored layout: the docked tree plus the set of panels that were
/// floating (in their own OS windows) when the layout was last saved. The caller
/// recreates a real, fully-wired window for each floating panel so a restored
/// float is never a windowless ghost.
pub struct RestoredLayout {
    pub tree: DockTree,
    pub floating: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutFile {
    schema: u32,
    root: DockNode,
    /// Panels torn out into their own floating OS windows.
    floating: Vec<String>,
}

/// Path to the live layout file for a project in global user state.
pub fn layout_path(paths: &AcaciaPaths, project_root: &Path) -> PathBuf {
    paths.dock_layout_file(project_root)
}

/// Persist the current tree and the set of floating panels. Best-effort: the
/// returned error is for the caller to log; a failed save must never block
/// editing.
pub fn save(
    paths: &AcaciaPaths,
    project_root: &Path,
    tree: &DockTree,
    floating: &[String],
) -> std::io::Result<()> {
    let file = LayoutFile {
        schema: DOCK_LAYOUT_SCHEMA_V1,
        root: tree.root.clone(),
        floating: floating.to_vec(),
    };
    let text = toml::to_string_pretty(&file)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    let path = layout_path(paths, project_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, text)
}

/// Load a saved layout. A missing file returns `Ok(None)`. Existing files must
/// declare schema v1 and satisfy every dock invariant; malformed, unsupported,
/// or semantically invalid files return an error.
///
/// No migration or partial repair happens here. The restored `floating` set is
/// exactly the saved v1 floating set after validation.
pub fn load(
    paths: &AcaciaPaths,
    project_root: &Path,
    availability: &PanelAvailability,
) -> std::io::Result<Option<RestoredLayout>> {
    let path = layout_path(paths, project_root);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let file: LayoutFile = toml::from_str(&text).map_err(|error| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("parse dock layout {}: {error}", path.display()),
        )
    })?;
    if file.schema != DOCK_LAYOUT_SCHEMA_V1 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "dock layout schema {} is unsupported; expected v1",
                file.schema
            ),
        ));
    }
    validate_layout_file(&file, availability).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("dock layout {} violates v1 invariants", path.display()),
        )
    })?;
    Ok(Some(RestoredLayout {
        tree: DockTree::new(file.root),
        floating: file.floating,
    }))
}

fn validate_layout_file(file: &LayoutFile, availability: &PanelAvailability) -> Option<()> {
    let mut docked = Vec::new();
    collect_docked_panels(&file.root, availability, &mut docked)?;

    let mut all = docked.clone();
    for panel in &file.floating {
        if !availability.contains(panel) || all.iter().any(|seen| seen == panel) {
            return None;
        }
        all.push(panel.clone());
    }

    for id in availability.descriptor_ids() {
        if !all.iter().any(|panel| panel == id) {
            return None;
        }
    }
    if all.len() != availability.descriptor_ids().count() {
        return None;
    }

    let tree = DockTree::new(file.root.clone());
    let mut normalized = tree.clone();
    normalized.normalize();
    if normalized != tree {
        return None;
    }

    Some(())
}

fn collect_docked_panels(
    node: &DockNode,
    availability: &PanelAvailability,
    docked: &mut Vec<String>,
) -> Option<()> {
    match node {
        DockNode::Leaf { tabs, .. } => {
            if tabs.is_empty() {
                return None;
            }
            let mut role = None;
            for tab in tabs {
                if !availability.contains(tab) {
                    return None;
                }
                let descriptor = panels::descriptor(tab)?;
                if docked.iter().any(|seen| seen == tab) {
                    return None;
                }
                match role {
                    None => role = Some(descriptor.role),
                    Some(existing) if existing == descriptor.role => {}
                    Some(_) => return None,
                }
                docked.push(tab.clone());
            }
            Some(())
        }
        DockNode::Split { children, .. } => {
            if children.len() < 2 {
                return None;
            }
            for child in children {
                if !child.weight.is_finite() || child.weight <= 0.0 {
                    return None;
                }
                collect_docked_panels(&child.node, availability, docked)?;
            }
            Some(())
        }
    }
}

#[cfg(test)]
#[path = "../tests/dock/persist/mod.rs"]
mod tests;
