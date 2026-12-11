use super::*;
use crate::settings_fields::SettingsCategory;
use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};

const BUSES: &str = "audio_buses";
const NEXT_PLAY_NOTICE: &str = "Settings change applies on next play.";

/// A settings category holding a list of bus records and a plain field.
fn bus_category(key: &str) -> SettingsCategory {
    let field = |key: &str, field_type| SettingsFieldDef {
        key: key.to_string(),
        label: key.to_string(),
        field_type,
        tooltip: None,
        range: None,
        variants: None,
    };
    let bus = field(
        "bus",
        SettingsFieldType::Record {
            fields: vec![
                field("name", SettingsFieldType::String),
                field("volume_db", SettingsFieldType::Float),
            ],
        },
    );
    SettingsCategory::new(
        key,
        key,
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Mixer".to_string(),
                fields: vec![
                    field("buses", SettingsFieldType::List { element: Box::new(bus) }),
                    field("master_db", SettingsFieldType::Float),
                ],
            }],
        },
    )
}

fn bus_host() -> (tempfile::TempDir, EditorFixture, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("buses");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let session = session.with_settings_categories(vec![bus_category(BUSES)]);
    let path = project_dir.join("settings/project/audio_buses.acaciadata");
    (temp, EditorFixture::with_session(session), path)
}

fn object(fields: &[(&str, EditorHostValue)]) -> EditorHostValue {
    EditorHostValue::Object(
        fields
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.clone()))
            .collect(),
    )
}

fn set(path: &str, value: &str) -> EditorHostValue {
    object(&[("path", path.into()), ("value", value.into())])
}

fn add(path: &str) -> EditorHostValue {
    object(&[("path", path.into()), ("op", "add".into())])
}

fn edit_fields(
    host: &mut EditorFixture,
    category: &str,
    revision: Option<&str>,
    label: &str,
    edits: Vec<EditorHostValue>,
) -> EditorHostResponse {
    let mut request = EditorHostRequest::new("Acacia.Editor.Settings.SettingsPage.EditFields")
        .with_argument("category", category.into())
        .with_argument("undoLabel", label.into())
        .with_argument("edits", EditorHostValue::List(edits));
    if let Some(revision) = revision {
        request = request.with_argument("revision", revision.into());
    }
    host.dispatch(request)
}

fn get_revision(host: &mut EditorFixture, category: &str) -> EditorHostResponse {
    host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Settings.SettingsPage.GetRevision")
            .with_argument("category", category.into()),
    )
}

fn revision(host: &mut EditorFixture) -> String {
    let response = get_revision(host, BUSES);
    assert!(response.is_success(), "{response:?}");
    response.value.unwrap().as_str().unwrap().to_string()
}

fn next_undo_label(host: &mut EditorFixture) -> Option<String> {
    let response = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.NextUndoLabel"));
    assert!(response.is_success(), "{response:?}");
    response.value.and_then(|label| label.as_str().map(str::to_string))
}

fn source(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn table(path: &Path) -> acacia_binary::Table {
    toml::from_str(&source(path)).unwrap()
}

fn bus_names(path: &Path) -> Vec<String> {
    table(path)["buses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|bus| bus.as_table().unwrap()["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_stale_route_edit_is_refused_and_writes_nothing() {
    let (_temp, mut host, path) = bus_host();
    let created = edit_fields(
        &mut host,
        BUSES,
        None,
        "Add a bus",
        vec![add("buses"), set("buses[0].name", "music")],
    );
    assert!(created.is_success(), "{created:?}");
    let read = revision(&mut host);

    let external = format!("master_db = -3.0\n{}", source(&path));
    std::fs::write(&path, &external).unwrap();

    let stale = edit_fields(
        &mut host,
        BUSES,
        Some(&read),
        "Rename a bus",
        vec![set("buses[0].name", "sfx")],
    );
    assert!(!stale.is_success(), "{stale:?}");
    assert_eq!(source(&path), external);
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Add a bus"));

    let current = revision(&mut host);
    assert_ne!(current, read);
    let edited = edit_fields(
        &mut host,
        BUSES,
        Some(&current),
        "Rename a bus",
        vec![set("buses[0].name", "sfx")],
    );
    assert!(edited.is_success(), "{edited:?}");
    assert_eq!(bus_names(&path), ["sfx"]);
    assert_eq!(table(&path)["master_db"].as_float(), Some(-3.0));
}

#[test]
fn a_route_edit_that_cannot_apply_in_full_writes_nothing() {
    let (_temp, mut host, path) = bus_host();
    let created = edit_fields(
        &mut host,
        BUSES,
        None,
        "Add a bus",
        vec![add("buses"), set("buses[0].name", "music")],
    );
    assert!(created.is_success(), "{created:?}");
    let before = source(&path);
    assert_eq!(
        revision(&mut host),
        acacia_asset::hash_bytes(before.as_bytes()).to_string()
    );

    let refused = [
        edit_fields(
            &mut host,
            BUSES,
            None,
            "Bad value",
            vec![set("buses[0].name", "sfx"), set("buses[0].volume_db", "loud")],
        ),
        edit_fields(
            &mut host,
            BUSES,
            None,
            "No index",
            vec![object(&[("path", "buses".into()), ("op", "remove".into())])],
        ),
        edit_fields(&mut host, BUSES, None, "Nothing", Vec::new()),
        edit_fields(
            &mut host,
            BUSES,
            Some("not a revision"),
            "Bad revision",
            vec![set("buses[0].name", "sfx")],
        ),
        edit_fields(
            &mut host,
            "no_such_category",
            None,
            "No category",
            vec![set("buses[0].name", "sfx")],
        ),
        get_revision(&mut host, "no_such_category"),
    ];
    for response in refused {
        assert!(!response.is_success(), "{response:?}");
    }
    assert_eq!(source(&path), before);
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Add a bus"));
}

#[test]
fn a_route_batch_is_one_undo_step_that_restores_the_source() {
    let (_temp, mut host, path) = bus_host();
    let before = "# Mixer\nmaster_db = 0.0\n\n[[buses]]\nname = \"music\"\nvolume_db = 0.0\n";
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, before).unwrap();
    let read = revision(&mut host);
    let prior_label = next_undo_label(&mut host);

    let edited = edit_fields(
        &mut host,
        BUSES,
        Some(&read),
        "Mix the buses",
        vec![
            add("buses"),
            set("buses[1].name", "sfx"),
            set("buses[1].volume_db", "-6"),
            object(&[
                ("path", "buses".into()),
                ("op", "move".into()),
                ("index", EditorHostValue::U64(1)),
                ("to", EditorHostValue::U64(0)),
            ]),
            set("master_db", "-3"),
        ],
    );
    assert!(edited.is_success(), "{edited:?}");
    let after = source(&path);
    assert_eq!(bus_names(&path), ["sfx", "music"]);
    assert_eq!(table(&path)["master_db"].as_float(), Some(-3.0));
    assert!(after.contains("# Mixer"), "{after}");
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Mix the buses"));

    let undone = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Undo"));
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(source(&path), before);
    assert_eq!(next_undo_label(&mut host), prior_label);

    let redone = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Redo"));
    assert!(redone.is_success(), "{redone:?}");
    assert_eq!(source(&path), after);
}

#[test]
fn a_route_edit_during_play_reports_next_play_only_for_project_settings() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("buses"), None).unwrap();
    session.set_settings_categories(vec![
        bus_category(BUSES),
        bus_category("mixer_view").with_scope(acacia_app::SettingsScope::User),
    ]);
    session.set_user_paths(Some(acacia_paths::AcaciaPaths::from_root(temp.path().join("user"))));
    session.install_play_backend(LogPlayBackend::new(Vec::new())).unwrap();
    session.enter_play_mode().unwrap();
    let mut host = EditorFixture::with_session(session);
    let notices = |host: &EditorFixture| {
        host.session
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.message == NEXT_PLAY_NOTICE)
            .count()
    };

    let user = edit_fields(
        &mut host,
        "mixer_view",
        None,
        "Set the view",
        vec![set("master_db", "-3")],
    );
    assert!(user.is_success(), "{user:?}");
    assert_eq!(notices(&host), 0);

    let project = edit_fields(&mut host, BUSES, None, "Set the master", vec![set("master_db", "-3")]);
    assert!(project.is_success(), "{project:?}");
    assert_eq!(notices(&host), 1);

    host.session.exit_play_mode().unwrap();
}

#[test]
fn settings_page_value_returns_provider_default_when_unset_and_authored_when_set() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().canonicalize().unwrap().join("defaults");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut defaults = acacia_binary::Table::new();
    defaults.insert("master_db".into(), acacia_binary::Value::Float(-2.5));
    let session = session.with_settings_categories(vec![bus_category(BUSES).with_defaults(defaults)]);
    let path = project_dir.join("settings/project/audio_buses.acaciadata");
    let mut host = EditorFixture::with_session(session);

    let read = |host: &mut EditorFixture| {
        let response = host.dispatch(
            EditorHostRequest::new("Acacia.Editor.Settings.SettingsPage.Value")
                .with_argument("field", format!("{BUSES}/master_db").into()),
        );
        assert!(response.is_success(), "{response:?}");
        match response.value {
            Some(EditorHostValue::String(value)) => value,
            other => panic!("expected string value, got {other:?}"),
        }
    };

    assert!(!path.exists());
    assert_eq!(read(&mut host), "-2.5");

    let written = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Settings.SettingsPage.Value")
            .with_argument("field", format!("{BUSES}/master_db").into())
            .with_argument("value", "-6".into()),
    );
    assert!(written.is_success(), "{written:?}");
    assert_eq!(written.value, Some(EditorHostValue::String("-6".into())));
    assert_eq!(read(&mut host), "-6");
    assert!(path.exists());

    let undone = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Undo"));
    assert!(undone.is_success(), "{undone:?}");
    assert!(!path.exists());
    assert_eq!(read(&mut host), "-2.5");
}
