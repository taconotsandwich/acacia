use super::*;

#[test]
fn package_editor_menus_shortcuts_and_validators_use_the_live_command_path() {
    crate::initialize_editor_registry();
    let fixture = Fixture::new(&["commands"]);
    let services = fixture.services();
    fixture.install(&services);
    {
        let _host = services.extension_scope();
        services.deliver_editor_events();
    }
    let selected = "menu:Fixture/Rust Selection";
    assert!(!services.extension_command_enabled(selected));
    assert!(matches!(
        services.execute_extension_command(selected),
        Err(crate::editor_services::ExtensionServiceError::CommandDisabled { .. })
    ));
    let snapshot = crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(&services);
    let menu = snapshot
        .menus
        .iter()
        .find(|menu| menu.command_id == "menu:Fixture/Rust Command")
        .unwrap();
    assert!(menu.unavailable.is_none());
    services.execute_extension_command(&menu.command_id).unwrap();
    let shortcut = snapshot
        .shortcuts
        .iter()
        .find(|shortcut| shortcut.command_id == "fixture.rust.shortcut")
        .unwrap();
    services.execute_extension_command(&shortcut.command_id).unwrap();
    services.execute_extension_command("menu:Fixture/Rust Relay").unwrap();
    {
        let _host = services.extension_scope();
        assert!(services.session().borrow_mut().create_node().is_success());
        services.deliver_editor_events();
    }
    assert!(services.extension_command_enabled(selected));
    services.execute_extension_command(selected).unwrap();
    assert_eq!(
        &fixture.calls()[2..],
        [
            "first:menu",
            "first:shortcut",
            "first:shortcut",
            "first:selection",
            "first:selectionCommand"
        ]
    );
    assert!(!services.extension_command_enabled("menu:Fixture/Broken"));
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("broken Rust validator"))
    );
    services.shutdown_with_host();
    assert!(services.execute_extension_command("menu:Fixture/Rust Command").is_err());
}

/// Package editors whose validators answer the state they hold, or whose
/// validators cannot be read when they hold none.
struct LinkedValidators(Option<serde_json::Value>);

impl acacia_editor_rs::LinkedEditors for LinkedValidators {
    fn plugins(&self) -> std::collections::BTreeSet<&'static str> {
        Default::default()
    }

    fn declarations(
        &self,
        _: &std::collections::BTreeSet<String>,
    ) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        unreachable!("only the validators are read")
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
        unreachable!("only the validators are read")
    }

    fn is_running(&self) -> bool {
        true
    }

    fn call(
        &self,
        operation: &str,
        _: &serde_json::Value,
    ) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        assert_eq!(operation, "disabledCommands");
        self.0.clone().ok_or(acacia_editor_rs::LinkedEditorError::NotRunning)
    }

    fn package_asset(
        &self,
        _: &std::collections::BTreeSet<String>,
        _: &str,
    ) -> Result<&'static [u8], acacia_editor_rs::PackageAssetError> {
        unreachable!("only the validators are read")
    }

    fn shutdown(&self, _: acacia_editor_rs::CodeUnloadReason) -> serde_json::Value {
        serde_json::Value::Null
    }
}

fn declared(provider: ExtensionProvider, ids: &[&str]) -> crate::managed_editor::LoadedEditorDeclarations {
    let commands = ids
        .iter()
        .map(|id| acacia_script_manifest::editor::CommandDeclaration {
            id: (*id).into(),
            display_name: (*id).into(),
            category: "Tests".into(),
            description: String::new(),
        })
        .collect();
    crate::managed_editor::LoadedEditorDeclarations::from_provider(
        crate::managed_editor::ManagedEditorDeclarations {
            commands,
            ..Default::default()
        },
        provider,
    )
}

#[test]
fn a_provider_whose_validators_cannot_be_read_disables_only_its_own_commands() {
    crate::initialize_editor_registry();
    let session = Rc::new(RefCell::new(acacia_editor::session::EditorSession::new()));
    let mut declarations = declared(ExtensionProvider::CoreClr, &["menu:Managed/Run"]);
    declarations
        .append(
            declared(ExtensionProvider::Linked, &["menu:Linked/On", "menu:Linked/Off"]),
            "managed",
            "linked",
        )
        .unwrap();
    let code = |managed_fails: bool, linked: Option<serde_json::Value>| {
        let managed = crate::test_support::editor_events::Recorder::with_failures(&session, managed_fails);
        managed.disable(&["menu:Managed/Run"]);
        super::super::ExtensionEditorCode {
            managed: Some(Rc::new(managed)),
            rust: vec![RustEditor::linked(Rc::new(LinkedValidators(linked)))],
            invocations: declarations.invocations.clone(),
            native: Default::default(),
            session: Rc::downgrade(&session),
        }
    };
    let entries = || session.borrow().snapshot().console_entries;
    let linked_answer = serde_json::json!({"disabled": ["menu:Linked/Off"], "failures": []});

    let before = entries().len();
    let disabled = code(true, Some(linked_answer)).disabled_commands().unwrap();
    assert_eq!(disabled, ["menu:Managed/Run", "menu:Linked/Off"]);
    let added: Vec<_> = entries()[before..]
        .iter()
        .map(|entry| (entry.level, entry.message.clone(), entry.source.clone()))
        .collect();
    assert_eq!(
        added,
        [(
            acacia_editor::state::ConsoleLevel::Error,
            "Editor menu validators could not be read, so their commands are disabled: a validator threw".to_owned(),
            "editor extensions".to_owned(),
        )]
    );

    let before = entries().len();
    let disabled = code(false, None).disabled_commands().unwrap();
    assert_eq!(disabled, ["menu:Managed/Run", "menu:Linked/Off", "menu:Linked/On"]);
    let added: Vec<_> = entries()[before..]
        .iter()
        .map(|entry| (entry.level, entry.message.clone(), entry.source.clone()))
        .collect();
    assert_eq!(
        added,
        [(
            acacia_editor::state::ConsoleLevel::Error,
            "Editor menu validators could not be read, so their commands are disabled: No linked Rust editor \
             session is running"
                .to_owned(),
            "Rust editor extensions".to_owned(),
        )]
    );
}
