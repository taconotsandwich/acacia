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

use acacia_paths::AcaciaPaths;
use serde::{Deserialize, Serialize};

use super::model::{DockNode, DockTree};
use super::registry;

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
    availability: &registry::PanelAvailability,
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

fn validate_layout_file(
    file: &LayoutFile,
    availability: &registry::PanelAvailability,
) -> Option<()> {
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
    availability: &registry::PanelAvailability,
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
                let Some(descriptor) = registry::descriptor(tab) else {
                    return None;
                };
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
mod tests {
    use super::*;
    use crate::dock::model::{DockNode, Orientation};

    /// A unique temp dir for one test, removed on drop.
    struct TempProject {
        root: PathBuf,
        project: PathBuf,
    }

    impl TempProject {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("acacia-dock-persist-{}-{tag}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let project = dir.join("project");
            fs::create_dir_all(&project).unwrap();
            TempProject { root: dir, project }
        }
        fn path(&self) -> &Path {
            &self.project
        }
        fn paths(&self) -> AcaciaPaths {
            AcaciaPaths::from_root(self.root.join("user"))
        }
    }

    impl Drop for TempProject {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn all_panels() -> registry::PanelAvailability {
        registry::PanelAvailability::all()
    }

    fn write_v1_layout(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("schema = {DOCK_LAYOUT_SCHEMA_V1}\n{body}")).unwrap();
    }

    #[test]
    fn save_then_load_round_trips_the_default_tree() {
        let project = TempProject::new("roundtrip");
        let paths = project.paths();
        let tree = registry::default_tree();
        save(&paths, project.path(), &tree, &[]).unwrap();
        let loaded = load(&paths, project.path(), &all_panels())
            .unwrap()
            .expect("a saved layout loads");
        assert_eq!(loaded.tree, tree);
        assert!(loaded.floating.is_empty());
        assert!(!project.path().join(".editor").exists());
    }

    #[test]
    fn load_missing_file_returns_none() {
        let project = TempProject::new("missing");
        assert!(load(&project.paths(), project.path(), &all_panels())
            .unwrap()
            .is_none());
    }

    #[test]
    fn load_requires_schema_v1() {
        let project = TempProject::new("schema-v1");
        let paths = project.paths();
        let path = layout_path(&paths, project.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let body = "floating = []\n[root]\nkind = \"leaf\"\ntabs = [\"viewport\"]\nselected = 0\n";

        fs::write(&path, body).unwrap();
        assert!(load(&paths, project.path(), &all_panels()).is_err());

        fs::write(&path, format!("schema = {}\n{body}", u32::MAX)).unwrap();
        let error = load(&paths, project.path(), &all_panels())
            .err()
            .expect("unsupported schemas must fail");
        assert!(error.to_string().contains("expected v1"));
    }

    #[test]
    fn load_rejects_layouts_that_mix_panel_homes() {
        let project = TempProject::new("mixed-homes");
        let paths = project.paths();
        let path = layout_path(&paths, project.path());
        write_v1_layout(
            &path,
            "[root]\nkind = \"leaf\"\ntabs = [\"timeline\", \"inspector\"]\nselected = 0\n",
        );
        assert!(
            load(&paths, project.path(), &all_panels()).is_err(),
            "layouts mixing tool panels with Inspector panels are invalid"
        );
    }

    #[test]
    fn load_rejects_unknown_panels() {
        let project = TempProject::new("unknown");
        let paths = project.paths();
        let tree = DockTree::new(DockNode::split(
            Orientation::Horizontal,
            vec![
                DockNode::leaf("viewport"),
                DockNode::leaf("ghost-panel-from-the-future"),
            ],
        ));
        save(&paths, project.path(), &tree, &[]).unwrap();
        assert!(load(&paths, project.path(), &all_panels()).is_err());
    }

    #[test]
    fn load_rejects_missing_builtin_panels() {
        let project = TempProject::new("missing-builtins");
        let paths = project.paths();
        let path = layout_path(&paths, project.path());
        write_v1_layout(
            &path,
            "floating = []\n[root]\nkind = \"leaf\"\ntabs = [\"viewport\"]\nselected = 0\n",
        );
        assert!(load(&paths, project.path(), &all_panels()).is_err());
    }

    #[test]
    fn load_rejects_panels_disabled_by_current_packages() {
        let project = TempProject::new("disabled-panel");
        let paths = project.paths();
        let tree = registry::default_tree();
        save(&paths, project.path(), &tree, &[]).unwrap();

        let packages = acacia_engine_packages::resolve_engine_packages(["acacia-render"]).unwrap();
        let availability = registry::PanelAvailability::for_packages(&packages);

        assert!(
            load(&paths, project.path(), &availability).is_err(),
            "a layout saved with Timeline/Animation/Build must not load when those packages are disabled"
        );
    }

    #[test]
    fn save_then_load_round_trips_the_floating_set() {
        let project = TempProject::new("floating-roundtrip");
        let paths = project.paths();
        let mut tree = registry::default_tree();
        tree.close_panel(registry::INSPECTOR);
        save(
            &paths,
            project.path(),
            &tree,
            &[registry::INSPECTOR.to_string()],
        )
        .unwrap();
        let loaded = load(&paths, project.path(), &all_panels())
            .unwrap()
            .expect("a layout with a float loads");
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
    fn load_rejects_unknown_floating_panels() {
        let project = TempProject::new("unknown-floating");
        let paths = project.paths();
        let tree = registry::default_tree();
        save(&paths, project.path(), &tree, &["ghost".to_string()]).unwrap();
        assert!(load(&paths, project.path(), &all_panels()).is_err());
    }

    #[test]
    fn load_rejects_panel_that_is_docked_and_floating() {
        let project = TempProject::new("docked-and-floating");
        let paths = project.paths();
        let tree = registry::default_tree();
        save(
            &paths,
            project.path(),
            &tree,
            &[registry::INSPECTOR.to_string()],
        )
        .unwrap();
        assert!(load(&paths, project.path(), &all_panels()).is_err());
    }

    #[test]
    fn load_rejects_duplicate_docked_panels() {
        let project = TempProject::new("duplicate-docked");
        let paths = project.paths();
        let path = layout_path(&paths, project.path());
        write_v1_layout(
            &path,
            "floating = [\"world-hierarchy\", \"asset-structure\", \"asset-preview\", \"game-view\", \"inspector\", \"assets\", \"log\", \"debugger\", \"profiler\", \"timeline\", \"animation\", \"tasks\"]\n\
             [root]\nkind = \"leaf\"\ntabs = [\"viewport\", \"viewport\"]\nselected = 0\n",
        );
        assert!(load(&paths, project.path(), &all_panels()).is_err());
    }

    #[test]
    fn load_rejects_missing_floating_field() {
        let project = TempProject::new("missing-floating");
        let paths = project.paths();
        let path = layout_path(&paths, project.path());
        write_v1_layout(
            &path,
            "[root]\nkind = \"leaf\"\ntabs = [\"viewport\"]\nselected = 0\n",
        );
        assert!(load(&paths, project.path(), &all_panels()).is_err());
    }
}
