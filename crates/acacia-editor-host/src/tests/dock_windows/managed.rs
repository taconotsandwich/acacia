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
[EditorWindow("dirty", Title = "Dirty Window")]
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
    public override void OnDisable() => Log("disable");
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
        "Title = \"Dirty Window\"",
        "Title = \"Dirty Window\", Dock = DockArea.Floating",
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
[EditorWindow("dirty", Title = "Static Title", Dock = DockArea.Right)]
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
[EditorWindow("dirty", Title = "Declared Title", Dock = DockArea.Right)]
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
