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
        let dir = std::env::temp_dir().join(format!("acacia-dock-persist-{}-{tag}", std::process::id()));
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

fn write_layout(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("schema = {DOCK_LAYOUT_SCHEMA}\n{body}")).unwrap();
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
fn load_requires_the_current_schema() {
    let project = TempProject::new("schema");
    let paths = project.paths();
    let path = layout_path(&paths, project.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let body = "floating = []\n[root]\nkind = \"leaf\"\ntabs = [\"viewport\"]\nselected = 0\n";

    fs::write(&path, body).unwrap();
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());

    let unsupported = DOCK_LAYOUT_SCHEMA + 1;
    fs::write(&path, format!("schema = {unsupported}\n{body}")).unwrap();
    let error = load(&paths, project.path(), &all_panels(), &[])
        .err()
        .expect("unsupported schemas must fail");
    assert_eq!(
        error.to_string(),
        format!("dock layout: unsupported version {unsupported}; expected {DOCK_LAYOUT_SCHEMA}")
    );
}

#[test]
fn load_rejects_layouts_that_mix_panel_homes() {
    let project = TempProject::new("mixed-homes");
    let paths = project.paths();
    let path = layout_path(&paths, project.path());
    write_layout(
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
    write_layout(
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
    save(&paths, project.path(), &tree, &[panels::INSPECTOR.to_string()]).unwrap();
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
fn load_rejects_empty_and_disabled_floating_panels() {
    let project = TempProject::new("invalid-floating");
    let paths = project.paths();
    let tree = registry::default_tree();
    save(&paths, project.path(), &tree, &[String::new()]).unwrap();
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering"]).unwrap();
    let availability = PanelAvailability::for_packages(&packages);
    let tree = registry::default_tree_for_availability(&availability);
    save(&paths, project.path(), &tree, &[panels::TIMELINE.to_string()]).unwrap();
    assert!(load(&paths, project.path(), &availability, &[]).is_err());
}

#[test]
fn load_rejects_panel_that_is_docked_and_floating() {
    let project = TempProject::new("docked-and-floating");
    let paths = project.paths();
    let tree = registry::default_tree();
    save(&paths, project.path(), &tree, &[panels::INSPECTOR.to_string()]).unwrap();
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
}

#[test]
fn load_rejects_duplicate_docked_panels() {
    let project = TempProject::new("duplicate-docked");
    let paths = project.paths();
    let path = layout_path(&paths, project.path());
    write_layout(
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
    write_layout(&path, "[root]\nkind = \"leaf\"\ntabs = [\"viewport\"]\nselected = 0\n");
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
}

#[test]
fn load_preserves_unloaded_extension_tabs_and_floating_panels() {
    use crate::dock::controller::DockState;
    use crate::dock::registry::Region;

    let project = TempProject::new("unloaded-extensions");
    let paths = project.paths();
    let descriptors = || {
        ["fixture.palette", "fixture.extra"]
            .into_iter()
            .map(|id| ManagedPanelDescriptor {
                id: id.into(),
                title: id.into(),
                closable: true,
                role: PanelRole::Tool,
                default_region: Region::Right,
                default_floating: false,
                min_size: None,
                max_size: None,
            })
            .collect::<Vec<_>>()
    };

    let mut first = DockState::with_paths(paths.clone());
    first.set_managed_panels(descriptors());
    first.bind_project(project.path().to_path_buf()).unwrap();
    first.open_or_select_panel("fixture.palette");
    first.open_or_select_panel("fixture.extra");
    assert!(first.float_panel("fixture.extra"));
    let expected_placement = first.tree().find_panel("fixture.palette").expect("docked palette");
    first.save().unwrap();

    // Load directly with no managed extensions loaded (simulating extension load failure).
    let restored = load(&paths, project.path(), &all_panels(), &[])
        .unwrap()
        .expect("saved layout with unloaded extensions must load");
    assert_eq!(
        restored.tree.find_panel("fixture.palette"),
        Some(expected_placement.clone())
    );
    assert_eq!(restored.floating, vec!["fixture.extra".to_string()]);

    // Bind in DockState with no extensions loaded: dormant tabs stay placed,
    // no floating OS window is requested for unloaded panels, min-size and
    // projection stay valid, and dormant tabs remain closable.
    let mut dormant = DockState::with_paths(paths);
    dormant.bind_project(project.path().to_path_buf()).unwrap();
    dormant.set_area(1200.0, 800.0);
    dormant.resolve();
    assert_eq!(
        dormant.tree().find_panel("fixture.palette"),
        Some(expected_placement.clone())
    );
    assert!(dormant.is_floating("fixture.extra"));
    assert!(
        dormant.floating_panels().is_empty(),
        "unloaded floating extension panels must not request OS windows"
    );
    assert_eq!(dormant.title_for("fixture.palette"), "fixture.palette");
    dormant.select_panel("fixture.palette");
    let leaf = dormant
        .layout()
        .leaves
        .iter()
        .map(|leaf| dormant.leaf(leaf))
        .find(|leaf| leaf.selected_panel == "fixture.palette")
        .expect("dormant tab projects into its leaf");
    assert!(!leaf.selected_panel_known);
    // Splitter drag beside a dormant tab uses fallback min-size without panicking.
    dormant.begin_splitter_drag(0, 300.0);
    dormant.update_splitter_drag(340.0);
    assert!(dormant.finish_splitter_drag());
    // Dropping a compatible built-in panel onto a leaf with a dormant tab still works.
    let (palette_path, _) = expected_placement;
    let (palette_leaf, palette_rect) = dormant
        .layout()
        .leaves
        .iter()
        .enumerate()
        .find(|(_, leaf)| leaf.path == palette_path)
        .map(|(index, leaf)| (index, leaf.rect))
        .unwrap();
    let cx = palette_rect.x() + palette_rect.width() / 2.0;
    let cy = palette_rect.y() + palette_rect.height() / 2.0;
    assert!(
        dormant
            .hover_zone_for_panel(palette_leaf, panels::LOG, cx, cy)
            .is_some(),
        "a dormant unloaded extension tab must not block compatible panel drops onto its leaf"
    );
    // Restoring extensions re-enables floating OS windows in place.
    dormant.set_managed_panels(descriptors());
    assert_eq!(dormant.floating_panels(), vec!["fixture.extra".to_string()]);
    // Dormant tabs can also be closed cleanly by the user.
    dormant.set_managed_panels(Vec::new());
    dormant.toggle_panel("fixture.palette");
    assert!(!dormant.is_panel_mounted("fixture.palette"));
    dormant.toggle_panel("fixture.extra");
    assert!(!dormant.is_panel_mounted("fixture.extra"));
}
