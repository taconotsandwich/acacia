use super::*;

#[test]
fn restart_restores_extra_window_ids_fields_and_floating_placement_before_loading_the_dock() {
    assert_restart(true);
}

#[test]
fn saved_window_fields_reopen_without_a_saved_dock_layout() {
    assert_restart(false);
}

fn assert_restart(with_layout: bool) {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let project = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(user.path());
    let marker = project.path().join("values.txt");
    let dotnet = managed_editor_dir();
    let source = r#"
using System.Collections.Generic;
using System.Linq;
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("restart.palette", Instances = EditorWindowInstances.Multiple)]
public sealed class Palette : EditorWindow {
    private static readonly List<Palette> created = new();
    public int Value = 1;
    public Palette() => created.Add(this);
    [MenuItem("Tests/Open Two")] public static void OpenTwo() {
        EditorWindows.Open<Palette>().Value = 42;
        EditorWindows.OpenNew<Palette>().Value = 7;
    }
    [MenuItem("Tests/Read")] public static void Read() => System.IO.File.WriteAllText(MARKER,
        string.Join(",", created.Select(window => window.Value).OrderBy(value => value)));
}
"#
    .replace(
        "MARKER",
        &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
    );
    let assembly = build_fixture_assembly(&dotnet, project.path(), &source);
    write(
        &project.path().join("acacia.toml"),
        "[project]\nname = \"window-restart\"\n[engine.packages]\nenabled = []\n",
    );
    let scripts = project.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    write(&scripts.join("fixture.csproj"), &fixture_project(&dotnet));
    let published = project.path().join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&published).unwrap();
    let published = published.join(format!("{FIXTURE_ASSEMBLY}.dll"));
    std::fs::copy(&assembly, &published).unwrap();
    let assembly_list = acacia_paths::project_cache_dir(project.path())
        .join("script-metadata/editor-assemblies.txt");
    std::fs::create_dir_all(assembly_list.parent().unwrap()).unwrap();
    write(&assembly_list, &format!("{}\n", published.display()));

    let first = services(project.path(), &paths);
    first.initialize_extensions(true).unwrap();
    first
        .execute_extension_command("menu:Tests/Open Two")
        .unwrap();
    let ids: Vec<_> = crate::managed_editor::open_windows()
        .unwrap()
        .into_keys()
        .collect();
    assert_eq!(ids.len(), 2);
    let extra = ids
        .iter()
        .find(|id| id.as_str() != "restart.palette")
        .unwrap();
    assert!(first.dock().borrow_mut().float_panel(extra));
    first.dock().borrow().save().unwrap();
    first.shutdown_with_host();
    drop(first);

    let fresh_user = tempfile::tempdir().unwrap();
    let restart_paths = if with_layout {
        paths.clone()
    } else {
        let fresh = acacia_paths::AcaciaPaths::from_root(fresh_user.path());
        let previous =
            crate::managed_editor::EditorWindowStateLocation::for_project(&paths, project.path())
                .unwrap();
        let next =
            crate::managed_editor::EditorWindowStateLocation::for_project(&fresh, project.path())
                .unwrap();
        let target = std::path::Path::new(&next.file);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::copy(previous.file, target).unwrap();
        assert!(!fresh.dock_layout_file(project.path()).exists());
        fresh
    };
    let second = services(project.path(), &restart_paths);
    second.initialize_extensions(true).unwrap();
    second.sync_extension_windows();
    assert_eq!(
        crate::managed_editor::open_windows()
            .unwrap()
            .into_keys()
            .collect::<Vec<_>>(),
        ids
    );
    second.execute_extension_command("menu:Tests/Read").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "7,42");
    if with_layout {
        assert!(
            second.dock().borrow().is_floating(extra),
            "the extra id must be known while the saved dock layout is loaded"
        );
    } else {
        assert!(
            ids.iter()
                .all(|id| second.dock().borrow().is_panel_mounted(id))
        );
    }
    assert!(
        !second
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Rejected dock layout"))
    );
    second.shutdown_with_host();
}

fn services(
    project: &std::path::Path,
    paths: &acacia_paths::AcaciaPaths,
) -> std::rc::Rc<crate::editor_services::EditorServices> {
    use crate::{
        editor_services::{EditorServiceInputs, EditorServices},
        render_coordinator::VisibleRenderers,
        viewport_contract::ViewportRenderer,
    };
    let prepared = crate::startup::prepare_editor(project, true, Some(paths)).unwrap();
    let (_, logs) = acacia_console::LogCollector::channel();
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let renderer = || ViewportRenderer::new_without_gpu(1, 1);
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let renderer = || ViewportRenderer::new(1, 1);
    std::rc::Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(prepared.session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::with_paths(paths.clone()),
            renderers: VisibleRenderers {
                viewport: renderer(),
                asset_preview: renderer(),
                game_view: renderer(),
            },
            thumbnail_renderer: renderer(),
            logs,
        })
        .unwrap(),
    )
}
