//! Per-project dock layout persistence.
//!
//! The live layout is serialized to `<project>/.editor/dock_layout.toml` (the
//! tree structure + split weights + tab order/selection, plus the set of panels
//! that were torn out into their own floating OS windows) and restored on launch.
//! Loading is defensive: tabs for panels no longer in the registry are dropped,
//! and any version mismatch / parse error / empty result falls back to the
//! default layout so a stale or corrupt file can never wedge the editor.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::model::{DockNode, DockTree};
use super::registry;

/// Layout schema version. Bump when the on-disk shape changes incompatibly; an
/// older file then falls back to the default layout.
const VERSION: u32 = 3;
const LAYOUT_DIR: &str = ".editor";
const LAYOUT_FILE: &str = "dock_layout.toml";

/// The restored layout: the docked tree plus the set of panels that were
/// floating (in their own OS windows) when the layout was last saved. The caller
/// recreates a real, fully-wired window for each floating panel so a restored
/// float is never a windowless ghost.
pub struct RestoredLayout {
    pub tree: DockTree,
    pub floating: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct LayoutFile {
    version: u32,
    root: DockNode,
    /// Panels torn out into their own floating OS windows. Defaulted so a current
    /// layout written before any panel floated (no `floating` key) still parses.
    #[serde(default)]
    floating: Vec<String>,
}

/// Path to the live layout file for a project.
pub fn layout_path(project_root: &Path) -> PathBuf {
    project_root.join(LAYOUT_DIR).join(LAYOUT_FILE)
}

/// Persist the current tree and the set of floating panels. Best-effort: the
/// returned error is for the caller to log; a failed save must never block
/// editing.
pub fn save(project_root: &Path, tree: &DockTree, floating: &[String]) -> std::io::Result<()> {
    let file = LayoutFile {
        version: VERSION,
        root: tree.root.clone(),
        floating: floating.to_vec(),
    };
    let text = toml::to_string_pretty(&file)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    let path = layout_path(project_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, text)
}

/// Load a saved layout, dropping tabs for panels no longer registered and
/// normalizing. Returns `None` (caller uses the default) when there is no file,
/// the version mismatches, the file is unparseable, or nothing survives.
///
/// The restored `floating` set is filtered to known panels and to ids absent
/// from the tree (a panel cannot be both docked and floating), so the caller can
/// trust it as the exact list of windows to recreate.
pub fn load(project_root: &Path) -> Option<RestoredLayout> {
    let text = fs::read_to_string(layout_path(project_root)).ok()?;
    let file: LayoutFile = toml::from_str(&text).ok()?;
    if file.version != VERSION {
        return None;
    }
    let mut tree = DockTree::new(file.root);
    tree.retain_panels(registry::is_known);
    if tree.mounted_panels().is_empty() {
        return None;
    }
    let mut floating: Vec<String> = file
        .floating
        .into_iter()
        .filter(|id| registry::is_known(id) && !tree.is_mounted(id))
        .collect();
    floating.dedup();
    Some(RestoredLayout { tree, floating })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::model::{DockNode, Orientation};

    /// A unique temp dir for one test, removed on drop.
    struct TempProject(PathBuf);

    impl TempProject {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("acacia-dock-persist-{}-{tag}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempProject(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempProject {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn save_then_load_round_trips_the_default_tree() {
        let project = TempProject::new("roundtrip");
        let tree = registry::default_tree();
        save(project.path(), &tree, &[]).unwrap();
        let loaded = load(project.path()).expect("a saved layout loads");
        assert_eq!(loaded.tree, tree);
        assert!(loaded.floating.is_empty());
    }

    #[test]
    fn load_missing_file_returns_none() {
        let project = TempProject::new("missing");
        assert!(load(project.path()).is_none());
    }

    #[test]
    fn load_rejects_a_version_mismatch() {
        let project = TempProject::new("badversion");
        let path = layout_path(project.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "version = 999\n[root]\nkind = \"leaf\"\ntabs = [\"viewport\"]\nselected = 0\n",
        )
        .unwrap();
        assert!(load(project.path()).is_none());
    }

    #[test]
    fn load_drops_unknown_panels() {
        let project = TempProject::new("unknown");
        // A tree containing a bogus panel id alongside a real one.
        let tree = DockTree::new(DockNode::split(
            Orientation::Horizontal,
            vec![
                DockNode::leaf("viewport"),
                DockNode::leaf("ghost-panel-from-the-future"),
            ],
        ));
        save(project.path(), &tree, &[]).unwrap();
        let loaded = load(project.path()).expect("survives filtering");
        assert_eq!(loaded.tree.mounted_panels(), vec!["viewport"]);
    }

    #[test]
    fn load_returns_none_when_nothing_survives_filtering() {
        let project = TempProject::new("allunknown");
        let tree = DockTree::new(DockNode::leaf("ghost"));
        save(project.path(), &tree, &[]).unwrap();
        assert!(load(project.path()).is_none());
    }

    #[test]
    fn save_then_load_round_trips_the_floating_set() {
        let project = TempProject::new("floating-roundtrip");
        // The tree no longer holds Inspector (it floated out); the floating set
        // records it. A saved layout with a floating panel must restore that
        // panel as floating — never as a docked tab and never silently dropped.
        let tree = DockTree::new(DockNode::leaf(registry::VIEWPORT));
        save(project.path(), &tree, &[registry::INSPECTOR.to_string()]).unwrap();
        let loaded = load(project.path()).expect("a layout with a float loads");
        assert!(
            !loaded.tree.is_mounted(registry::INSPECTOR),
            "a floating panel is not also docked"
        );
        assert_eq!(
            loaded.floating,
            vec![registry::INSPECTOR.to_string()],
            "the floating panel survives the round-trip for window recreation"
        );
    }

    #[test]
    fn load_filters_floating_set_to_known_undocked_panels() {
        let project = TempProject::new("floating-filtered");
        let path = layout_path(project.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Hand-write a layout whose floating list contains: an unknown id, a panel
        // that is ALSO mounted in the tree, and a clean floating panel. Only the
        // last may survive — a panel can never be both docked and floating, and
        // unknown ids never recreate a window.
        fs::write(
            &path,
            "version = 3\nfloating = [\"ghost\", \"viewport\", \"inspector\"]\n\
             [root]\nkind = \"leaf\"\ntabs = [\"viewport\"]\nselected = 0\n",
        )
        .unwrap();
        let loaded = load(project.path()).expect("loads");
        assert_eq!(
            loaded.floating,
            vec![registry::INSPECTOR.to_string()],
            "unknown and already-docked ids are filtered from the floating set"
        );
    }

    #[test]
    fn load_tolerates_a_current_file_without_a_floating_key() {
        let project = TempProject::new("no-floating-key");
        let path = layout_path(project.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // A current-version file written before any panel floated omits the
        // `floating` key.
        fs::write(
            &path,
            "version = 3\n[root]\nkind = \"leaf\"\ntabs = [\"viewport\"]\nselected = 0\n",
        )
        .unwrap();
        let loaded = load(project.path()).expect("loads without a floating key");
        assert!(loaded.floating.is_empty());
    }
}
