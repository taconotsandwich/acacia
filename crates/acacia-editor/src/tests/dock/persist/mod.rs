use super::*;
use crate::dock::model::{DockNode, Orientation};
use crate::dock::registry;

mod roundtrip;

/// A unique temp dir for one test, removed on drop.
struct TempProject {
    root: PathBuf,
    project: PathBuf,
}

impl TempProject {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("acacia-dock-persist-{}-{tag}", std::process::id()));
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

fn all_panels() -> PanelAvailability {
    PanelAvailability::all()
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
    let loaded = load(&paths, project.path(), &all_panels(), &[])
        .unwrap()
        .expect("a saved layout loads");
    assert_eq!(loaded.tree, tree);
    assert!(loaded.floating.is_empty());
    assert!(!project.path().join(".editor").exists());
}

#[test]
fn load_missing_file_returns_none() {
    let project = TempProject::new("missing");
    assert!(
        load(&project.paths(), project.path(), &all_panels(), &[])
            .unwrap()
            .is_none()
    );
}

#[test]
fn load_requires_schema_v1() {
    let project = TempProject::new("schema-v1");
    let paths = project.paths();
    let path = layout_path(&paths, project.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let body = "floating = []\n[root]\nkind = \"leaf\"\ntabs = [\"viewport\"]\nselected = 0\n";

    fs::write(&path, body).unwrap();
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());

    fs::write(&path, format!("schema = {}\n{body}", u32::MAX)).unwrap();
    let error = load(&paths, project.path(), &all_panels(), &[])
        .err()
        .expect("unsupported schemas must fail");
    assert_eq!(
        error.to_string(),
        format!("dock layout: unsupported version {}; expected 1", u32::MAX)
    );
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
        load(&paths, project.path(), &all_panels(), &[]).is_err(),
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
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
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
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
}

#[test]
fn load_rejects_panels_disabled_by_current_packages() {
    let project = TempProject::new("disabled-panel");
    let paths = project.paths();
    let tree = registry::default_tree();
    save(&paths, project.path(), &tree, &[]).unwrap();

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering"]).unwrap();
    let availability = PanelAvailability::for_packages(&packages);

    assert!(
        load(&paths, project.path(), &availability, &[]).is_err(),
        "a layout saved with Timeline/Animation/Build must not load when those packages are disabled"
    );
}

#[test]
fn save_then_load_round_trips_the_floating_set() {
    let project = TempProject::new("floating-roundtrip");
    let paths = project.paths();
    let mut tree = registry::default_tree();
    tree.close_panel(panels::INSPECTOR);
    save(
        &paths,
        project.path(),
        &tree,
        &[panels::INSPECTOR.to_string()],
    )
    .unwrap();
    let loaded = load(&paths, project.path(), &all_panels(), &[])
        .unwrap()
        .expect("a layout with a float loads");
    assert!(
        !loaded.tree.is_mounted(panels::INSPECTOR),
        "a floating panel is not also docked"
    );
    assert_eq!(
        loaded.floating,
        vec![panels::INSPECTOR.to_string()],
        "the floating panel survives the round-trip for window recreation"
    );
}

#[test]
fn load_rejects_unknown_floating_panels() {
    let project = TempProject::new("unknown-floating");
    let paths = project.paths();
    let tree = registry::default_tree();
    save(&paths, project.path(), &tree, &["ghost".to_string()]).unwrap();
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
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
        &[panels::INSPECTOR.to_string()],
    )
    .unwrap();
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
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
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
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
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
}
