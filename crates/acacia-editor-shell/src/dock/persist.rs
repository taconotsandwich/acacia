//! Per-project dock layout persistence.
//!
//! The live layout is serialized to `<project>/.editor/dock_layout.toml` (the
//! tree structure + split weights + tab order/selection) and restored on launch.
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
const VERSION: u32 = 1;
const LAYOUT_DIR: &str = ".editor";
const LAYOUT_FILE: &str = "dock_layout.toml";

#[derive(Serialize, Deserialize)]
struct LayoutFile {
    version: u32,
    root: DockNode,
}

/// Path to the live layout file for a project.
pub fn layout_path(project_root: &Path) -> PathBuf {
    project_root.join(LAYOUT_DIR).join(LAYOUT_FILE)
}

/// Persist the current tree. Best-effort: the returned error is for the caller
/// to log; a failed save must never block editing.
pub fn save(project_root: &Path, tree: &DockTree) -> std::io::Result<()> {
    let file = LayoutFile {
        version: VERSION,
        root: tree.root.clone(),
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
pub fn load(project_root: &Path) -> Option<DockTree> {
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
    Some(tree)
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
        save(project.path(), &tree).unwrap();
        let loaded = load(project.path()).expect("a saved layout loads");
        assert_eq!(loaded, tree);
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
        save(project.path(), &tree).unwrap();
        let loaded = load(project.path()).expect("survives filtering");
        assert_eq!(loaded.mounted_panels(), vec!["viewport"]);
    }

    #[test]
    fn load_returns_none_when_nothing_survives_filtering() {
        let project = TempProject::new("allunknown");
        let tree = DockTree::new(DockNode::leaf("ghost"));
        save(project.path(), &tree).unwrap();
        assert!(load(project.path()).is_none());
    }
}
