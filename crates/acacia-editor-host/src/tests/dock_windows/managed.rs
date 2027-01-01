use std::{cell::RefCell, rc::Rc};

use crate::document_workflow::SaveDecision;
use crate::editor_services::{EditorServiceInputs, EditorServices};
use crate::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
    fixture::{MANAGED_TEST_LOCK, build_fixture_assembly, managed_editor_dir},
};
use crate::test_support::world_view::TestWorldView;

const DIRTY_WINDOW: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("dirty", DisplayName = "Dirty Window")]
public sealed class DirtyWindow : EditorWindow
{
    public bool FailSave = SAVE_FAILURE;
    public DirtyWindow() { HasUnsavedChanges = true; }
    private static void Log(string name) => System.IO.File.AppendAllText(MARKER, name + "\n");
    protected override string SaveChangesMessage => "Save the palette edits?";
    protected override void SaveChanges()
    {
        Log("save");
        base.SaveChanges();
        if (FailSave) throw new System.InvalidOperationException("save failed");
    }
    protected override void DiscardChanges() { Log("discard"); base.DiscardChanges(); }
    protected override void OnDisable() => Log("disable");
    protected override void OnClosed() => Log("closed");
}
"#;

fn drain(fixture: &tempfile::TempDir) -> String {
    let marker = fixture.path().join("close.txt");
    let log = std::fs::read_to_string(&marker).unwrap_or_default();
    std::fs::write(marker, "").unwrap();
    log
}

fn window_fixture(source: &str) -> (tempfile::TempDir, Rc<EditorServices>, std::path::PathBuf) {
    crate::initialize_editor_registry();
    let fixture = tempfile::tempdir().unwrap();
    let source = source.replace(
        "MARKER",
        &serde_json::to_string(fixture.path().join("close.txt").to_str().unwrap()).unwrap(),
    );
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &[("DirtyWindow.cs", &source)]);
    let (_, logs) = acacia_console::LogCollector::channel();
    let renderer = || TestWorldView::new(1, 1);
    let services = Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(acacia_editor::session::EditorSession::new())),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(renderer()),
                asset_preview: Box::new(renderer()),
                game_view: Box::new(renderer()),
                thumbnails: Box::new(renderer()),
            }),
            logs,
        })
        .unwrap(),
    );
    services.session().borrow_mut().new_world(None);
    let declarations = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            declarations,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services.dock().borrow_mut().open_or_select_panel("dirty");
    services.sync_extension_windows();
    (fixture, services, assembly)
}

#[test]
fn user_close_with_unsaved_changes_prompts_then_runs_on_closed() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, services, _) = window_fixture(&DIRTY_WINDOW.replace("SAVE_FAILURE", "false"));
    let instance = services.extension_window_content("dirty").unwrap().instance;
    services.dock().borrow_mut().toggle_panel("dirty");
    services.sync_extension_windows();
    assert!(
        services.extension_window_content("dirty").is_some(),
        "a dirty window must stay alive while its close prompt waits for an answer"
    );
    let prompts = services.take_window_close_prompts();
    assert_eq!(prompts.len(), 1);
    let canceled = &prompts[0];
    assert_eq!(canceled.instance, instance);
    assert_eq!(canceled.title, "Dirty Window");
    assert_eq!(canceled.message, "Save the palette edits?");
    services.sync_extension_windows();
    assert!(
        services.take_window_close_prompts().is_empty(),
        "a pending prompt is sent once"
    );
    services.complete_window_close(canceled, SaveDecision::Cancel).unwrap();
    assert!(drain(&fixture).is_empty());
    assert!(services.dock().borrow().is_panel_mounted("dirty"));

    assert!(services.dock().borrow_mut().float_panel("dirty"));
    services.sync_extension_windows();
    assert!(services.request_extension_window_close("dirty").unwrap());
    let floating = services.take_window_close_prompts().pop().unwrap();
    services.complete_window_close(&floating, SaveDecision::Cancel).unwrap();
    assert!(
        services.dock().borrow().is_floating("dirty"),
        "Cancel preserves the floating placement"
    );
    assert_eq!(services.extension_window_content("dirty").unwrap().instance, instance);
    assert!(drain(&fixture).is_empty());

    assert!(services.request_extension_window_close("dirty").unwrap());
    let saving = services.take_window_close_prompts().pop().unwrap();
    assert_ne!(saving.request, canceled.request);
    services.complete_window_close(canceled, SaveDecision::Save).unwrap();
    assert!(
        drain(&fixture).is_empty(),
        "an old answer cannot complete another request"
    );
    services.complete_window_close(&saving, SaveDecision::Save).unwrap();
    assert_eq!(drain(&fixture), "save\ndisable\nclosed\n");
    assert!(services.extension_window_content("dirty").is_none());
    assert!(!services.dock().borrow().is_panel_mounted("dirty"));

    services.dock().borrow_mut().open_or_select_panel("dirty");
    services.sync_extension_windows();
    services.complete_window_close(&saving, SaveDecision::Save).unwrap();
    assert!(
        drain(&fixture).is_empty(),
        "an old instance's answer cannot close its replacement"
    );
    assert!(services.request_extension_window_close("dirty").unwrap());
    let discard = services.take_window_close_prompts().pop().unwrap();
    services.complete_window_close(&discard, SaveDecision::Discard).unwrap();
    assert_eq!(drain(&fixture), "discard\ndisable\nclosed\n");
    assert!(services.extension_window_content("dirty").is_none());
    services.shutdown_with_host();
}

#[test]
fn a_failed_save_keeps_the_window_dirty_and_does_not_run_on_closed() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, services, _) = window_fixture(&DIRTY_WINDOW.replace("SAVE_FAILURE", "true"));
    assert!(services.request_extension_window_close("dirty").unwrap());
    let prompt = services.take_window_close_prompts().pop().unwrap();
    let error = services.complete_window_close(&prompt, SaveDecision::Save).unwrap_err();
    assert!(error.to_string().contains("save failed"));
    assert_eq!(drain(&fixture), "save\n");
    assert!(services.extension_window_content("dirty").is_some());
    assert!(services.request_extension_window_close("dirty").unwrap());
    let retry = services.take_window_close_prompts().pop().unwrap();
    assert_ne!(retry.request, prompt.request);
    services.complete_window_close(&retry, SaveDecision::Discard).unwrap();
    assert_eq!(drain(&fixture), "discard\ndisable\nclosed\n");
    services.shutdown_with_host();
}

#[test]
fn failed_native_creation_retires_without_a_user_close_callback() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let source = DIRTY_WINDOW.replace("SAVE_FAILURE", "false").replace(
        "DisplayName = \"Dirty Window\"",
        "DisplayName = \"Dirty Window\", Dock = DockArea.Floating",
    );
    let (fixture, services, _) = window_fixture(&source);
    services.complete_floating_window("dirty", Err("creation failed".into()));
    assert_eq!(drain(&fixture), "disable\n");
    assert!(services.take_window_close_prompts().is_empty());
    assert!(services.extension_window_content("dirty").is_none());
    services.shutdown_with_host();
}

#[test]
fn a_close_requested_from_a_selection_hook_publishes_its_prompt_without_a_document() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let source = DIRTY_WINDOW.replace("SAVE_FAILURE", "false").replace(
        "public bool FailSave",
        "protected override void OnSelectionChanged() => Close();\n    public bool FailSave",
    );
    let (_fixture, services, _) = window_fixture(&source);
    let _scope = services.extension_scope();
    services.session().borrow_mut().create_node();
    services.deliver_editor_events();
    services.sync_extension_windows();
    let prompts = services.take_window_close_prompts();
    assert_eq!(
        prompts.len(),
        1,
        "an event hook's close request reaches the frontend without a document forwarding actions"
    );
    services
        .complete_window_close(&prompts[0], SaveDecision::Cancel)
        .unwrap();
    services.shutdown_with_host();
}

#[test]
fn reload_does_not_run_on_closed() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, services, assembly) = window_fixture(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("dirty")]
public sealed class ReloadWindow : EditorWindow
{
    protected override void OnClosed() => System.IO.File.AppendAllText(MARKER, "closed\n");
    [OnCodeDeinitializing]
    private static void BeforeReload()
    {
        if (EditorWindows.TryFind<ReloadWindow>(out var window)) window.Close();
    }
}
"#,
    );
    let declarations = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            declarations,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services.sync_extension_windows();
    let marker = fixture.path().join("close.txt");
    assert!(
        !marker.exists(),
        "reloading disables the old window without a user close callback"
    );
    services.shutdown_with_host();
    assert!(!marker.exists(), "editor shutdown is not a user window close either");
}

#[test]
fn runtime_title_and_unsaved_state_reach_dock_and_survive_reload() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, services, assembly) = window_fixture(
        r#"
using System.Numerics;
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("dirty", DisplayName = "Static Title", Dock = DockArea.Right)]
public sealed class RuntimePropsWindow : EditorWindow
{
    [MenuItem("Tests/Update Props")]
    public static void UpdateProps()
    {
        var window = EditorWindows.Open<RuntimePropsWindow>();
        window.Apply();
    }

    private void Apply()
    {
        Title = "Updated Title";
        MinSize = new Vector2(420.0f, 260.0f);
        MaxSize = new Vector2(640.0f, 480.0f);
        HasUnsavedChanges = true;
    }
}
"#,
    );
    assert_eq!(services.dock().borrow().title_for("dirty"), "Static Title");
    services.execute_extension_command("menu:Tests/Update Props").unwrap();
    assert_eq!(
        services.dock().borrow().title_for("dirty"),
        "Updated Title",
        "runtime Title must override the static declaration title in the dock"
    );
    assert_eq!(services.dock().borrow().panel_min_size("dirty"), Some([420.0, 260.0]));
    assert_eq!(
        services.dock().borrow().panel_max_size("dirty"),
        Some([Some(640.0), Some(480.0)])
    );
    let declarations = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            declarations,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services.sync_extension_windows();
    assert_eq!(
        services.dock().borrow().title_for("dirty"),
        "Updated Title",
        "runtime Title must survive reload"
    );
    assert_eq!(services.dock().borrow().panel_min_size("dirty"), Some([420.0, 260.0]));
    assert_eq!(
        services.dock().borrow().panel_max_size("dirty"),
        Some([Some(640.0), Some(480.0)])
    );
    assert!(services.request_extension_window_close("dirty").unwrap());
    let prompts = services.take_window_close_prompts();
    assert_eq!(prompts.len(), 1, "HasUnsavedChanges must survive reload");
    assert_eq!(prompts[0].title, "Updated Title");
    services
        .complete_window_close(&prompts[0], SaveDecision::Discard)
        .unwrap();
    services.shutdown_with_host();
}

#[test]
fn constructor_base_properties_follow_recompiled_assembly_while_runtime_edits_survive() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let source = |title: &str, min_w: f32, min_h: f32| {
        format!(
            r#"
using System.Numerics;
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("dirty", DisplayName = "Declared Title", Dock = DockArea.Right)]
public sealed class CtorPropsWindow : EditorWindow
{{
    public CtorPropsWindow()
    {{
        Title = "{title}";
        MinSize = new Vector2({min_w}f, {min_h}f);
    }}

    [MenuItem("Tests/Set Runtime Title")]
    public static void SetRuntimeTitle()
    {{
        var window = EditorWindows.Open<CtorPropsWindow>();
        window.Title = "Runtime Title";
    }}
}}
"#
        )
    };
    let (fixture, services, _) = window_fixture(&source("V1 Title", 300.0, 200.0));
    assert_eq!(services.dock().borrow().title_for("dirty"), "V1 Title");
    assert_eq!(services.dock().borrow().panel_min_size("dirty"), Some([300.0, 200.0]));

    let reload_with = |title: &str, min_w: f32, min_h: f32| {
        let v = source(title, min_w, min_h);
        let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &[("DirtyWindow.cs", &v)]);
        let declarations = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                declarations,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
        services.sync_extension_windows();
    };

    reload_with("V2 Title", 400.0, 300.0);
    assert_eq!(
        services.dock().borrow().title_for("dirty"),
        "V2 Title",
        "unchanged constructor Title must follow the reloaded assembly"
    );
    assert_eq!(
        services.dock().borrow().panel_min_size("dirty"),
        Some([400.0, 300.0]),
        "unchanged constructor MinSize must follow the reloaded assembly"
    );

    services
        .execute_extension_command("menu:Tests/Set Runtime Title")
        .unwrap();
    assert_eq!(services.dock().borrow().title_for("dirty"), "Runtime Title");

    reload_with("V3 Title", 450.0, 320.0);
    assert_eq!(
        services.dock().borrow().title_for("dirty"),
        "Runtime Title",
        "runtime-edited Title must survive first reload"
    );
    assert_eq!(
        services.dock().borrow().panel_min_size("dirty"),
        Some([450.0, 320.0]),
        "unchanged constructor MinSize must still follow the reloaded assembly"
    );

    reload_with("V4 Title", 480.0, 360.0);
    assert_eq!(
        services.dock().borrow().title_for("dirty"),
        "Runtime Title",
        "runtime-edited Title must survive second reload too"
    );
    assert_eq!(
        services.dock().borrow().panel_min_size("dirty"),
        Some([480.0, 360.0]),
        "unchanged constructor MinSize must keep following the reloaded assembly"
    );
    services.shutdown_with_host();
}

#[test]
fn asset_menu_item_receives_selected_asset_action_context() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, services, _) = window_fixture(
        r#"
using Acacia.Editor;
using Acacia.Editor.Authoring;
using Acacia.Editor.Windows;
[EditorWindow("dirty")]
public sealed class AssetActionWindow : EditorWindow { }
public static class AssetMenuProbe
{
    [MenuItem("Assets/Inspect Note")]
    public static void Inspect(AssetActionContext context) =>
        System.IO.File.WriteAllText(MARKER, $"{context.ActionId}|{context.Asset}|{context.Path}");
}
"#,
    );
    let error = services
        .execute_extension_command("menu:Assets/Inspect Note")
        .unwrap_err()
        .to_string();
    assert!(error.contains("requires a selected asset"), "{error}");

    let asset_id = acacia_core::AssetId::new().to_string();
    let asset_path = "assets/notes/readme.txt".to_string();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![acacia_editor::state::AssetEntry::new(
        asset_id.clone(),
        "readme",
        "text",
        asset_path.clone(),
    )]);
    let mut session = acacia_editor::session::EditorSession::from_state(state);
    assert!(session.select_asset(&asset_id).is_success());
    *services.session().borrow_mut() = session;
    services.execute_extension_command("menu:Assets/Inspect Note").unwrap();
    let recorded = std::fs::read_to_string(fixture.path().join("close.txt")).unwrap();
    assert_eq!(recorded, format!("menu:Assets/Inspect Note|{asset_id}|{asset_path}"));
    services.shutdown_with_host();
}

#[test]
fn asset_menu_item_enforces_extensions_on_execution() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, services, _) = window_fixture(
        r#"
using Acacia.Editor;
using Acacia.Editor.Authoring;
using Acacia.Editor.Windows;
[EditorWindow("dirty")]
public sealed class AssetFilterWindow : EditorWindow { }
public static class AssetFilterProbe
{
    [MenuItem("Assets/Inspect Filtered", Extensions = new[] { ".txt" })]
    public static void InspectFiltered(AssetActionContext context) =>
        System.IO.File.AppendAllText(MARKER, $"inspect:{context.Path}\n");

    [MenuItem("Assets/Touch Filtered", Extensions = new[] { ".txt" })]
    public static void TouchFiltered() =>
        System.IO.File.AppendAllText(MARKER, "touch\n");

    [MenuItem("Assets/Inspect Unfiltered")]
    public static void InspectUnfiltered(AssetActionContext context) =>
        System.IO.File.AppendAllText(MARKER, $"any:{context.Path}\n");
}
"#,
    );
    let marker = fixture.path().join("close.txt");

    assert!(matches!(
        services.execute_extension_command("menu:Assets/Inspect Filtered"),
        Err(crate::editor_services::ExtensionServiceError::CommandDisabled { .. })
    ));
    assert!(matches!(
        services.execute_extension_command("menu:Assets/Touch Filtered"),
        Err(crate::editor_services::ExtensionServiceError::CommandDisabled { .. })
    ));
    let unfiltered_error = services
        .execute_extension_command("menu:Assets/Inspect Unfiltered")
        .unwrap_err()
        .to_string();
    assert!(
        unfiltered_error.contains("requires a selected asset"),
        "{unfiltered_error}"
    );
    assert!(!marker.exists(), "refused asset actions must not invoke C# handlers");

    let png_id = acacia_core::AssetId::new().to_string();
    let txt_id = acacia_core::AssetId::new().to_string();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        acacia_editor::state::AssetEntry::new(png_id.clone(), "logo", "image", "assets/icons/logo.png"),
        acacia_editor::state::AssetEntry::new(txt_id.clone(), "readme", "text", "assets/notes/readme.txt"),
    ]);
    let mut session = acacia_editor::session::EditorSession::from_state(state);
    assert!(session.select_asset(&png_id).is_success());
    *services.session().borrow_mut() = session;

    assert!(matches!(
        services.execute_extension_command("menu:Assets/Inspect Filtered"),
        Err(crate::editor_services::ExtensionServiceError::CommandDisabled { .. })
    ));
    assert!(matches!(
        services.execute_extension_command("menu:Assets/Touch Filtered"),
        Err(crate::editor_services::ExtensionServiceError::CommandDisabled { .. })
    ));
    assert!(
        !marker.exists(),
        "extension-filtered asset actions must refuse a selected .png without running C#"
    );

    assert!(services.session().borrow_mut().select_asset(&txt_id).is_success());
    services
        .execute_extension_command("menu:Assets/Inspect Filtered")
        .unwrap();
    services
        .execute_extension_command("menu:Assets/Touch Filtered")
        .unwrap();
    let recorded = std::fs::read_to_string(&marker).unwrap();
    assert_eq!(recorded, "inspect:assets/notes/readme.txt\ntouch\n");
    services.shutdown_with_host();
}

#[test]
fn failed_extension_reload_keeps_extension_tabs_in_dock_layout() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, services, assembly) = window_fixture(&DIRTY_WINDOW.replace("SAVE_FAILURE", "false"));
    let project_root = fixture.path().join("project");
    std::fs::create_dir_all(&project_root).unwrap();
    std::fs::write(
        project_root.join("fallback-dock.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("fallback-dock", project_root.display().to_string(), "ready");
    *services.session().borrow_mut() = acacia_editor::session::EditorSession::from_state(state);

    let placement = services
        .dock()
        .borrow()
        .tree()
        .find_panel("dirty")
        .expect("dirty window is docked before reload failure");

    struct StopFailsProducer;
    impl DeclarationProducer for StopFailsProducer {
        fn reload_declarations(
            &self,
            _: crate::managed_editor::DeclarationLoadRequest<'_>,
            validate: &dyn Fn(
                &crate::managed_editor::ManagedEditorDeclarations,
            ) -> Result<(), crate::managed_editor::ManagedEditorLoadError>,
            before_stop: &dyn Fn() -> Result<(), crate::managed_editor::ManagedEditorLoadError>,
            _: &dyn Fn()
                -> Result<crate::managed_editor::NativeLibraries, crate::managed_editor::ManagedEditorLoadError>,
        ) -> Result<crate::managed_editor::ManagedEditorDeclarations, crate::managed_editor::ManagedEditorLoadError>
        {
            let candidate = crate::managed_editor::ManagedEditorDeclarations::default();
            validate(&candidate)?;
            before_stop()?;
            Err(crate::managed_editor::ManagedEditorLoadError::BootstrapFailed {
                code: -2,
                detail: "simulated compile/reload failure".into(),
            })
        }
    }

    let err = services
        .reload_extensions_with(None, &StopFailsProducer, &|| Ok(Default::default()))
        .unwrap_err();
    assert!(err.to_string().contains("simulated compile/reload failure"), "{err}");
    assert_eq!(
        services.dock().borrow().tree().find_panel("dirty"),
        Some(placement.clone()),
        "fallback to built-ins after a failed reload must keep extension tabs in place"
    );
    services.sync_extension_windows();
    assert_eq!(
        services.dock().borrow().tree().find_panel("dirty"),
        Some(placement.clone()),
        "syncing extension windows while unloaded must keep dormant tabs in place"
    );

    // Recovering with a valid reload brings the window back in its original slot.
    services
        .reload_extensions_with(Some(&assembly), &CoreClrDeclarationProducer, &|| Ok(Default::default()))
        .unwrap();
    services.sync_extension_windows();
    assert_eq!(
        services.dock().borrow().tree().find_panel("dirty"),
        Some(placement),
        "recovered extension window must resume in its original dock slot"
    );
    assert!(services.extension_window_content("dirty").is_some());
    services.shutdown_with_host();
}

#[test]
fn clean_reload_removes_deleted_dormant_extension_tabs_and_restores_recovered_multi_instance_tabs() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(user.path());

    let panel = |id: &str| acacia_editor::dock::controller::ManagedPanelDescriptor {
        id: id.into(),
        title: id.into(),
        role: acacia_editor::panels::PanelRole::Tool,
        default_region: acacia_editor::dock::registry::Region::Right,
        closable: true,
        default_floating: false,
        min_size: None,
        max_size: None,
    };

    // Save a dock layout containing 4 extension panels (2 docked, 2 floating).
    let mut initial_dock = acacia_editor::dock::controller::DockState::with_paths(paths.clone());
    initial_dock.bind_project(project.clone()).unwrap();
    initial_dock.set_managed_panels(vec![
        panel("deleted.ext.window"),
        panel("deleted.ext.float"),
        panel("recovered.ext:1"),
        panel("recovered.ext:2"),
    ]);
    assert!(initial_dock.open_or_select_panel("recovered.ext:1"));
    assert!(initial_dock.open_or_select_panel("deleted.ext.window"));
    assert!(initial_dock.open_or_select_panel("deleted.ext.float"));
    assert!(initial_dock.float_panel("deleted.ext.float"));
    assert!(initial_dock.open_or_select_panel("recovered.ext:2"));
    assert!(initial_dock.float_panel("recovered.ext:2"));
    let expected_docked = initial_dock
        .tree()
        .find_panel("recovered.ext:1")
        .expect("recovered.ext:1 is docked");
    initial_dock.save().unwrap();

    // Load the layout before any extensions are registered, leaving all 4 dormant.
    let mut dormant_dock = acacia_editor::dock::controller::DockState::with_paths(paths);
    dormant_dock.bind_project(project).unwrap();
    assert!(dormant_dock.is_panel_mounted("deleted.ext.window"));
    assert!(dormant_dock.is_floating("deleted.ext.float"));
    assert!(dormant_dock.is_panel_mounted("recovered.ext:1"));
    assert!(dormant_dock.is_floating("recovered.ext:2"));
    assert!(!dormant_dock.floating_panels().contains(&"deleted.ext.float".to_owned()));
    assert!(!dormant_dock.floating_panels().contains(&"recovered.ext:2".to_owned()));

    let (_, logs) = acacia_console::LogCollector::channel();
    let renderer = || TestWorldView::new(1, 1);
    let services = Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(acacia_editor::session::EditorSession::new())),
            managed_editor: Default::default(),
            dock: dormant_dock,
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(renderer()),
                asset_preview: Box::new(renderer()),
                game_view: Box::new(renderer()),
                thumbnails: Box::new(renderer()),
            }),
            logs,
        })
        .unwrap(),
    );

    // Clean reload declares only `recovered.ext` (Multiple); deleted dormant tabs must go.
    let mut declarations = crate::managed_editor::ManagedEditorDeclarations::default();
    declarations
        .windows
        .push(crate::managed_editor::EditorWindowDeclaration {
            id: "recovered.ext".into(),
            title: "Recovered".into(),
            category: "Tools".into(),
            default_dock_area: "Right".into(),
            instances: acacia_script_manifest::editor::EditorWindowInstances::Multiple,
            opens: Vec::new(),
        });
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            declarations,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();

    let dock = services.dock().borrow();
    assert!(
        !dock.is_panel_mounted("deleted.ext.window"),
        "deleted dormant docked extension tab must be removed on a clean reload"
    );
    assert!(
        !dock.is_panel_mounted("deleted.ext.float"),
        "deleted dormant floating extension tab must be removed on a clean reload"
    );
    assert_eq!(
        dock.tree().find_panel("recovered.ext:1"),
        Some(expected_docked),
        "recovered multi-instance docked tab must keep its saved slot"
    );
    assert!(
        dock.is_floating("recovered.ext:2"),
        "recovered multi-instance floating tab must stay floating"
    );
    assert!(
        dock.floating_panels().contains(&"recovered.ext:2".to_owned()),
        "recovered multi-instance floating tab must be registered as a known floating panel"
    );
}

#[test]
fn initialize_extensions_prunes_removed_tabs_on_clean_start_and_keeps_them_on_failed_start() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("startup-dock.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let dotnet = managed_editor_dir();
    let source = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("dirty", DisplayName = "Dirty Window", Dock = DockArea.Right)]
public sealed class StartupKeptWindow : EditorWindow { }
"#;
    let assembly = build_fixture_assembly(&dotnet, dir.path(), &[("DirtyWindow.cs", source)]);
    let scripts = project.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(
        scripts.join("fixture.csproj"),
        crate::managed_editor::fixture::fixture_project(&dotnet),
    )
    .unwrap();
    let published_dir = acacia_paths::editor_scripts_native_dir(&project);
    std::fs::create_dir_all(&published_dir).unwrap();
    let published = published_dir.join(format!("{}.dll", crate::managed_editor::fixture::FIXTURE_ASSEMBLY));
    std::fs::copy(&assembly, &published).unwrap();
    let assembly_list = acacia_paths::editor_script_metadata_assembly_list(&project);
    std::fs::create_dir_all(assembly_list.parent().unwrap()).unwrap();
    std::fs::write(&assembly_list, format!("{}\n", published.display())).unwrap();

    let paths = acacia_paths::AcaciaPaths::from_root(user.path());
    let panel = |id: &str| acacia_editor::dock::controller::ManagedPanelDescriptor {
        id: id.into(),
        title: id.into(),
        role: acacia_editor::dock::registry::role_for_region(acacia_editor::dock::registry::Region::Right),
        default_region: acacia_editor::dock::registry::Region::Right,
        closable: true,
        default_floating: false,
        min_size: None,
        max_size: None,
    };

    let mut initial_dock = acacia_editor::dock::controller::DockState::with_paths(paths.clone());
    initial_dock.set_panel_availability(crate::startup::initial_panel_availability(Some(&project)));
    initial_dock.bind_project(project.clone()).unwrap();
    initial_dock.set_managed_panels(vec![
        panel("dirty"),
        panel("removed.startup.docked"),
        panel("removed.startup.float"),
    ]);
    assert!(initial_dock.open_or_select_panel("dirty"));
    assert!(initial_dock.open_or_select_panel("removed.startup.docked"));
    assert!(initial_dock.open_or_select_panel("removed.startup.float"));
    assert!(initial_dock.float_panel("removed.startup.float"));
    let expected_dirty = initial_dock.tree().find_panel("dirty").expect("dirty is docked");
    let expected_removed = initial_dock
        .tree()
        .find_panel("removed.startup.docked")
        .expect("removed tab is docked");
    initial_dock.save().unwrap();

    let make_services = || {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_project("startup-dock", project.display().to_string(), "ready");
        let (_, logs) = acacia_console::LogCollector::channel();
        let renderer = || TestWorldView::new(1, 1);
        Rc::new(
            EditorServices::new(EditorServiceInputs {
                session: Rc::new(RefCell::new(acacia_editor::session::EditorSession::from_state(state))),
                managed_editor: Default::default(),
                dock: acacia_editor::dock::controller::DockState::with_paths(paths.clone()),
                world_views: Some(crate::world_view::WorldViews {
                    viewport: Box::new(renderer()),
                    asset_preview: Box::new(renderer()),
                    game_view: Box::new(renderer()),
                    thumbnails: Box::new(renderer()),
                }),
                logs,
            })
            .unwrap(),
        )
    };

    // Failed startup falls back to built-ins and keeps every saved extension tab dormant.
    let failed = make_services();
    failed
        .initialize_extensions_with(false, &|_| {}, &|| {
            Err(crate::managed_editor::ManagedEditorLoadError::Project(
                "simulated startup failure".into(),
            ))
        })
        .unwrap();
    {
        let dock = failed.dock().borrow();
        assert_eq!(dock.tree().find_panel("dirty"), Some(expected_dirty.clone()));
        assert_eq!(dock.tree().find_panel("removed.startup.docked"), Some(expected_removed));
        assert!(dock.is_floating("removed.startup.float"));
        assert!(!dock.floating_panels().contains(&"removed.startup.float".to_owned()));
    }
    failed.shutdown_with_host();
    drop(failed);

    // Clean startup keeps declared extension tabs and prunes removed ones.
    let clean = make_services();
    clean
        .initialize_extensions_with(true, &|_| {}, &|| Ok(Default::default()))
        .unwrap();
    {
        let dock = clean.dock().borrow();
        assert_eq!(
            dock.tree().find_panel("dirty"),
            Some(expected_dirty),
            "declared extension tab must keep its saved slot on clean startup"
        );
        assert!(
            !dock.is_panel_mounted("removed.startup.docked"),
            "removed docked extension tab must be pruned on clean startup"
        );
        assert!(
            !dock.is_panel_mounted("removed.startup.float"),
            "removed floating extension tab must be pruned on clean startup"
        );
    }
    clean.shutdown_with_host();
}

#[test]
fn managed_window_state_persists_through_host_store_with_linked_entries_and_post_construction_properties() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let project = fixture.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(user.path());
    let location = crate::managed_editor::EditorWindowStateLocation::for_project(&paths, &project).unwrap();

    let empty_fields = acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap();
    let linked_capture = serde_json::json!({
        "windows": [{
            "id": "linked.panel",
            "declarationId": "linked.panel",
            "fields": empty_fields,
            "title": "Linked Saved",
            "minSize": [280.0, 140.0],
            "maxSize": [null, null],
            "unsaved": false,
            "updateInterval": {"secs": 0, "nanos": 100_000_000}
        }]
    });
    crate::managed_editor::write_rust_window_state(&location, "Linked", &linked_capture).unwrap();

    let source = |title: &str, min_w: f32, min_h: f32| {
        format!(
            r#"
using System.Numerics;
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("dirty", DisplayName = "Declared Title", Dock = DockArea.Right)]
public sealed class UnifiedStateWindow : EditorWindow
{{
    public int Count = 1;
    public UnifiedStateWindow()
    {{
        Title = "{title}";
        MinSize = new Vector2({min_w}f, {min_h}f);
    }}

    [MenuItem("Tests/Mutate Unified")]
    public static void Mutate()
    {{
        var window = EditorWindows.Open<UnifiedStateWindow>();
        window.Count = 99;
        window.Title = "Runtime Unified Title";
    }}
}}
"#
        )
    };

    let make_services = || {
        crate::initialize_editor_registry();
        let (_, logs) = acacia_console::LogCollector::channel();
        let renderer = || TestWorldView::new(1, 1);
        Rc::new(
            EditorServices::new(EditorServiceInputs {
                session: Rc::new(RefCell::new(acacia_editor::session::EditorSession::new())),
                managed_editor: Default::default(),
                dock: acacia_editor::dock::controller::DockState::with_paths(paths.clone()),
                world_views: Some(crate::world_view::WorldViews {
                    viewport: Box::new(renderer()),
                    asset_preview: Box::new(renderer()),
                    game_view: Box::new(renderer()),
                    thumbnails: Box::new(renderer()),
                }),
                logs,
            })
            .unwrap(),
        )
    };

    let v1_assembly = build_fixture_assembly(
        &managed_editor_dir(),
        fixture.path(),
        &[("DirtyWindow.cs", &source("V1 Title", 300.0, 200.0))],
    );
    let first = make_services();
    {
        let _host = first.extension_scope();
        let state = crate::managed_editor::ManagedWindowStateInput::load(location.clone());
        let declarations = CoreClrDeclarationProducer
            .startup_declarations(Some(&v1_assembly), Some(&state), &[], &|_| Ok(()))
            .unwrap();
        first
            .install_extensions(LoadedEditorDeclarations::from_provider(
                declarations,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    }
    first.dock().borrow_mut().open_or_select_panel("dirty");
    first.sync_extension_windows();
    first.execute_extension_command("menu:Tests/Mutate Unified").unwrap();
    assert_eq!(first.dock().borrow().title_for("dirty"), "Runtime Unified Title");
    first.shutdown_with_host();
    drop(first);

    let persisted = std::fs::read(&location.file).unwrap();
    assert!(
        !persisted.windows(4).any(|window| window == b"ACWS"),
        "CoreClr window state must persist through the unified host store, not C# ACWS"
    );
    assert_eq!(
        persisted.windows(4).filter(|window| *window == b"AEWE").count(),
        2,
        "both Linked and CoreClr entries must share the unified AEWE entry payload"
    );
    assert_eq!(
        crate::managed_editor::read_rust_window_state(&location, "Linked").unwrap(),
        (linked_capture.clone(), vec![])
    );

    let v2_assembly = build_fixture_assembly(
        &managed_editor_dir(),
        fixture.path(),
        &[("DirtyWindow.cs", &source("V2 Title", 420.0, 260.0))],
    );
    let second = make_services();
    {
        let _host = second.extension_scope();
        let state = crate::managed_editor::ManagedWindowStateInput::load(location.clone());
        let declarations = CoreClrDeclarationProducer
            .startup_declarations(Some(&v2_assembly), Some(&state), &[], &|_| Ok(()))
            .unwrap();
        second
            .install_extensions(LoadedEditorDeclarations::from_provider(
                declarations,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    }
    second.sync_extension_windows();
    assert_eq!(
        second.dock().borrow().title_for("dirty"),
        "Runtime Unified Title",
        "post-construction Title edit must survive restart through the host store"
    );
    assert_eq!(
        second.dock().borrow().panel_min_size("dirty"),
        Some([420.0, 260.0]),
        "unchanged constructor MinSize must follow the recompiled assembly on restart"
    );
    assert_eq!(
        crate::managed_editor::read_rust_window_state(&location, "Linked").unwrap(),
        (linked_capture, vec![])
    );
    second.shutdown_with_host();
}
