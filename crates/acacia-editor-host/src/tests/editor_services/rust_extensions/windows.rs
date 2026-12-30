use super::*;
use crate::document_workflow::SaveDecision;
use std::time::{Duration, Instant};

#[test]
fn package_editor_windows_follow_mounts_prompts_events_intervals_and_reload_in_memory() {
    let fixture = Fixture::new(&[]);
    let control = fixture.project.path().join("window-control");
    let services = fixture.services();
    fixture.install(&services);
    services.dock().borrow_mut().open_or_select_panel("fixture.window");
    services.sync_extension_windows();
    let first = services.extension_window_content("fixture.window").unwrap();
    assert_eq!(first.document.as_deref(), Some("assets/editor/Palette.html"));
    assert!(services.extension_window_error("fixture.window").is_none());
    let initial = fixture.calls();
    assert!(initial.ends_with(&[
        "first:window.construct:0".into(),
        "first:window.enable:0".into(),
        "first:window.gui:0".into(),
        "first:window.visible:0".into()
    ]));
    services.dock().borrow_mut().float_panel("fixture.window");
    services.sync_extension_windows();
    services.dock().borrow_mut().dock_floating_panel("fixture.window");
    services.sync_extension_windows();
    assert_eq!(
        services.extension_window_content("fixture.window").unwrap().instance,
        first.instance
    );
    assert_eq!(fixture.calls(), initial);
    services.focus_extension_window(None, Some("fixture.window"));
    services.focus_extension_window(None, Some("fixture.window"));
    let now = Instant::now();
    {
        let _scope = services.extension_scope();
        assert!(!services.update_extension_windows(now));
        assert!(!services.update_extension_windows(now + Duration::from_millis(24)));
        assert!(services.update_extension_windows(now + Duration::from_millis(25)));
        services.session().borrow_mut().create_node();
        services.deliver_editor_events();
        services.postprocess_assets(crate::import_watcher::ImportedAssetChanges {
            events: vec![crate::import_watcher::AssetChangeEvent::imported(
                acacia_core::AssetId::new(),
                "assets/test.asset",
            )],
        });
        services.deliver_editor_events();
    }
    let calls = fixture.calls();
    for event in ["focus", "update", "hierarchy", "selection", "project"] {
        assert!(
            calls
                .iter()
                .any(|call| call.starts_with(&format!("first:window.{event}:"))),
            "{calls:?}"
        );
    }
    services.execute_extension_command("menu:Fixture/New Window").unwrap();
    let ids = services.extension_window_ids();
    let other = ids.iter().find(|id| id.starts_with("fixture.window:")).unwrap().clone();
    assert!(services.dock().borrow_mut().float_panel(&other));
    services.sync_extension_windows();
    services.execute_extension_command("menu:Fixture/Dirty Window").unwrap();
    assert!(services.request_extension_window_close("fixture.window").unwrap());
    let prompt = services.take_window_close_prompts().pop().unwrap();
    services.complete_window_close(&prompt, SaveDecision::Cancel).unwrap();
    services.complete_window_close(&prompt, SaveDecision::Discard).unwrap();
    assert!(services.extension_window_content("fixture.window").is_some());
    std::fs::write(&control, "save").unwrap();
    services.request_extension_window_close("fixture.window").unwrap();
    let prompt = services.take_window_close_prompts().pop().unwrap();
    assert!(
        services
            .complete_window_close(&prompt, SaveDecision::Save)
            .unwrap_err()
            .to_string()
            .contains("fixture save failed")
    );
    services.request_extension_window_close("fixture.window").unwrap();
    let prompt = services.take_window_close_prompts().pop().unwrap();
    services.complete_window_close(&prompt, SaveDecision::Discard).unwrap();
    assert!(services.extension_window_content("fixture.window").is_none());
    assert!(
        fixture
            .calls()
            .iter()
            .any(|call| call.starts_with("first:window.closed:"))
    );
    std::fs::write(&control, "").unwrap();
    services.dock().borrow_mut().open_or_select_panel("fixture.window");
    services.sync_extension_windows();
    {
        let _scope = services.extension_scope();
        services.update_extension_windows(now + Duration::from_millis(1000));
        services.update_extension_windows(now + Duration::from_millis(1025));
    }
    services.dock().borrow_mut().open_or_select_panel("fixture.capture");
    services.sync_extension_windows();
    let before_reload = fixture.calls().len();
    let old_instance = services.extension_window_content("fixture.window").unwrap().instance;
    fixture.revise("second");
    std::fs::write(&control, "capture").unwrap();
    {
        let _scope = services.extension_scope();
        let rejected = crate::managed_editor::load_project_startup_declarations(
            fixture.project.path(),
            None,
            None,
            None,
            &fixture.linked(&services),
            crate::managed_editor::ReloadHooks {
                before_stop: &|| services.retire_asset_previews(),
                retire_rust: &|| services.retire_rust_editor_for_reload(),
                replace_native_plugins: &crate::managed_editor::NativeLibraries::new,
            },
        );
        assert!(rejected.unwrap_err().to_string().contains("fixture capture refused"));
    }
    assert_eq!(
        fixture.calls().len(),
        before_reload,
        "failed capture retired the old session"
    );
    assert_eq!(
        services.extension_window_content("fixture.window").unwrap().instance,
        old_instance
    );
    std::fs::write(&control, "").unwrap();
    fixture.install(&services);
    services.sync_extension_windows();
    assert_ne!(
        services.extension_window_content("fixture.window").unwrap().instance,
        old_instance
    );
    assert!(services.dock().borrow().is_floating(&other));
    let reloaded = &fixture.calls()[before_reload..];
    assert!(
        reloaded.iter().any(|call| call == "first:window.disable:1"),
        "{reloaded:?}"
    );
    assert!(
        reloaded.iter().any(|call| call == "second:window.enable:1"),
        "{reloaded:?}"
    );
    let disabled = reloaded
        .iter()
        .position(|call| call.starts_with("first:window.disable:"))
        .unwrap();
    let unloading = reloaded.iter().position(|call| call == "first:unloading").unwrap();
    let loaded = reloaded.iter().position(|call| call == "second:loaded").unwrap();
    let enabled = reloaded
        .iter()
        .position(|call| call.starts_with("second:window.enable:"))
        .unwrap();
    assert!(disabled < unloading && unloading < loaded && loaded < enabled);
    assert!(!reloaded.iter().any(|call| call.contains("window.closed")));
    let stopped_at = fixture.calls().len();
    services.shutdown_with_host();
    assert!(
        !fixture.calls()[stopped_at..]
            .iter()
            .any(|call| call.contains("window.closed"))
    );
}

/// The fixture's `fixture.floating` only opens in a native window of its
/// own, so a failed native window leaves it no dock home to fall back to.
#[test]
fn a_package_editor_window_whose_native_window_fails_to_open_is_retired() {
    let fixture = Fixture::new(&[]);
    let services = fixture.services();
    fixture.install(&services);
    services.dock().borrow_mut().open_or_select_panel("fixture.floating");
    services.sync_extension_windows();
    assert!(services.dock().borrow().is_floating("fixture.floating"));
    assert!(services.extension_window_content("fixture.floating").is_some());
    let before = fixture.calls().len();

    services.complete_floating_window("fixture.floating", Err("creation failed".into()));

    assert!(!services.dock().borrow().is_panel_mounted("fixture.floating"));
    assert!(services.extension_window_content("fixture.floating").is_none());
    assert_eq!(fixture.calls()[before..], ["first:floating.disable".to_owned()]);
    services.shutdown_with_host();
}

struct FailingFocusEditors(std::cell::Cell<bool>);

impl acacia_editor_rs::LinkedEditors for FailingFocusEditors {
    fn plugins(&self) -> std::collections::BTreeSet<&'static str> {
        Default::default()
    }

    fn declarations(
        &self,
        _: &std::collections::BTreeSet<String>,
    ) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        unreachable!("no declarations needed")
    }

    fn initialize(
        &self,
        _: &std::collections::BTreeSet<String>,
        _: Option<&std::path::Path>,
        _: &serde_json::Value,
        _: acacia_editor_rs::CodeLoadReason,
        _: Box<
            dyn Fn(
                acacia_editor_rs::native::HostRequest,
            ) -> Result<serde_json::Value, acacia_editor_protocol::EditorHostError>,
        >,
    ) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        unreachable!("not initialized")
    }

    fn is_running(&self) -> bool {
        true
    }

    fn call(
        &self,
        operation: &str,
        _: &serde_json::Value,
    ) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        if operation == "windowFocus" && self.0.get() {
            return Err(acacia_editor_rs::LinkedEditorError::NotRunning);
        }
        Ok(serde_json::json!({"open": {}, "registered": [], "closePrompts": []}))
    }

    fn package_asset(
        &self,
        _: &std::collections::BTreeSet<String>,
        _: &str,
    ) -> Result<&'static [u8], acacia_editor_rs::PackageAssetError> {
        unreachable!("no package assets")
    }

    fn shutdown(&self, _: acacia_editor_rs::CodeUnloadReason) -> serde_json::Value {
        serde_json::Value::Null
    }
}

#[test]
fn focus_extension_window_reports_each_failure_once_to_the_console() {
    crate::initialize_editor_registry();
    let editors = std::rc::Rc::new(FailingFocusEditors(std::cell::Cell::new(true)));
    let services = std::rc::Rc::new(
        EditorServices::new(crate::editor_services::EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(acacia_editor::session::EditorSession::new())),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: None,
            logs: acacia_console::LogCollector::channel().1,
        })
        .unwrap()
        .with_linked_editors(editors.clone()),
    );
    let errors = || {
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| {
                entry.source == "editor windows" && entry.message.contains("No linked Rust editor session is running")
            })
            .count()
    };

    services.focus_extension_window(None, None);
    services.focus_extension_window(None, None);
    assert_eq!(errors(), 1, "repeated identical focus errors must log once");

    editors.0.set(false);
    services.focus_extension_window(None, None);

    editors.0.set(true);
    services.focus_extension_window(None, None);
    assert_eq!(errors(), 2, "a new failure after a success must log again");
}
