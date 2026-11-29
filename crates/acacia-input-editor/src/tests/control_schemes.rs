use acacia_app::AuthoringSettingsProvider;
use acacia_editor::session::{EditorCommandResult, EditorCommandStatus, EditorSession};
use acacia_editor::settings_fields::SettingsCategory;
use acacia_input::config::InputConfig;

const INPUT_PATH: &str = "settings/project/input.acaciadata";

const INPUT: &str = r#"type = "InputSettings"
log_capacity = 120

# Keyboard and mouse share one scheme.
[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true

[input.schemes.Gamepad]
requires = ["Gamepad"]
"#;

struct Input {
    _temp: tempfile::TempDir,
    session: EditorSession,
    file: std::path::PathBuf,
}

fn input(source: &str) -> Input {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("input-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.set_settings_categories(vec![
        SettingsCategory::new("input", "Input", acacia_input::InputSettings::schema())
            .with_type_name("InputSettings"),
    ]);
    let file = project_dir.join(INPUT_PATH);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, source).unwrap();
    Input {
        _temp: temp,
        session,
        file,
    }
}

impl Input {
    fn set(&mut self, field: &str, value: &str) -> EditorCommandResult {
        self.session
            .set_project_setting(&format!("input/{field}"), value)
    }

    fn row(&self, field: &str) -> Option<String> {
        self.session.project_setting(&format!("input/{field}"))
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.file).unwrap()
    }

    fn undo(&mut self) {
        let undone = self.session.undo();
        assert_eq!(undone.status, EditorCommandStatus::Succeeded, "{undone:?}");
    }
}

/// The schemes the input system reads from `source`: name, required
/// layouts and whether it is the default, in declaration order.
fn runtime_schemes(source: &str) -> Vec<(String, Vec<String>, bool)> {
    let table = acacia_app::decode_authored_settings_table(source.as_bytes()).unwrap();
    InputConfig::from_value(acacia_binary::Value::Table(table))
        .unwrap()
        .schemes
        .into_iter()
        .map(|scheme| (scheme.name, scheme.requires, scheme.default))
        .collect()
}

fn scheme(name: &str, requires: &[&str], default: bool) -> (String, Vec<String>, bool) {
    (
        name.to_string(),
        requires.iter().map(|layout| layout.to_string()).collect(),
        default,
    )
}

fn assert_status(result: &EditorCommandResult, status: EditorCommandStatus) {
    assert_eq!(result.status, status, "{result:?}");
}

#[test]
fn adding_a_scheme_appends_it_with_its_requires() {
    let mut input = input(INPUT);

    assert_status(
        &input.set("schemes[2].name", "Touch"),
        EditorCommandStatus::Succeeded,
    );
    assert_eq!(
        input.text(),
        format!("{INPUT}\n[input.schemes.Touch]\nrequires = []\n")
    );
    assert_status(
        &input.set("schemes[2].requires", " TouchScreen, ,Pen "),
        EditorCommandStatus::Succeeded,
    );
    let text = input.text();
    assert_eq!(
        text,
        format!("{INPUT}\n[input.schemes.Touch]\nrequires = [\"TouchScreen\", \"Pen\"]\n")
    );
    assert_eq!(
        runtime_schemes(&text),
        vec![
            scheme("KeyboardMouse", &["Keyboard", "Mouse"], true),
            scheme("Gamepad", &["Gamepad"], false),
            scheme("Touch", &["TouchScreen", "Pen"], false),
        ]
    );
    assert_eq!(input.row("schemes[2].name").as_deref(), Some("Touch"));
    assert_eq!(
        input.row("schemes[2].requires").as_deref(),
        Some("TouchScreen, Pen")
    );
    assert_eq!(input.row("schemes[2].default").as_deref(), Some("false"));
    assert_eq!(input.row("schemes[2].position").as_deref(), Some("2"));
    assert_eq!(input.row("schemes[3].name").as_deref(), Some(""));

    // A name a scheme already has, or an index past the add row, is
    // refused; an empty name adds nothing.
    assert_status(
        &input.set("schemes[3].name", "Gamepad"),
        EditorCommandStatus::Failed,
    );
    assert_status(
        &input.set("schemes[4].name", "Pen"),
        EditorCommandStatus::Failed,
    );
    assert_status(
        &input.set("schemes[3].name", " "),
        EditorCommandStatus::NoOp,
    );
    assert_eq!(input.text(), text);

    input.undo();
    input.undo();
    assert_eq!(input.text(), INPUT);

    // The first scheme a project declares is its default.
    let bare = "type = \"InputSettings\"\nlog_capacity = 120\n";
    let mut input = self::input(bare);
    assert_status(
        &input.set("schemes[0].name", "Gamepad"),
        EditorCommandStatus::Succeeded,
    );
    let text = input.text();
    assert_eq!(
        text,
        format!("{bare}\n[input.schemes.Gamepad]\nrequires = []\ndefault = true\n")
    );
    assert_eq!(runtime_schemes(&text), vec![scheme("Gamepad", &[], true)]);
}

#[test]
fn marking_a_scheme_default_clears_the_old_default() {
    let mut input = input(INPUT);

    assert_status(
        &input.set("schemes[1].default", "true"),
        EditorCommandStatus::Succeeded,
    );
    let text = input.text();
    assert_eq!(
        text,
        INPUT
            .replace(
                "requires = [\"Keyboard\", \"Mouse\"]\ndefault = true\n",
                "requires = [\"Keyboard\", \"Mouse\"]\n",
            )
            .replace(
                "requires = [\"Gamepad\"]\n",
                "requires = [\"Gamepad\"]\ndefault = true\n",
            )
    );
    assert_eq!(
        runtime_schemes(&text),
        vec![
            scheme("KeyboardMouse", &["Keyboard", "Mouse"], false),
            scheme("Gamepad", &["Gamepad"], true),
        ]
    );
    assert_eq!(input.row("schemes[0].default").as_deref(), Some("false"));
    assert_eq!(input.row("schemes[1].default").as_deref(), Some("true"));

    // The default is replaced, never unmarked; unmarking another scheme or
    // marking the default again changes nothing.
    assert_status(
        &input.set("schemes[1].default", "false"),
        EditorCommandStatus::Failed,
    );
    assert_status(
        &input.set("schemes[0].default", "false"),
        EditorCommandStatus::NoOp,
    );
    assert_status(
        &input.set("schemes[1].default", "true"),
        EditorCommandStatus::NoOp,
    );
    assert_status(
        &input.set("schemes[0].default", "yes"),
        EditorCommandStatus::Failed,
    );
    assert_eq!(input.text(), text);

    input.undo();
    assert_eq!(input.text(), INPUT);
}

#[test]
fn removing_the_default_scheme_makes_the_first_remaining_scheme_the_default() {
    let three = format!("{INPUT}\n[input.schemes.Touch]\nrequires = [\"TouchScreen\"]\n");
    let mut input = input(&three);
    let header = "type = \"InputSettings\"\nlog_capacity = 120\n";

    assert_status(
        &input.set("schemes[0].name", ""),
        EditorCommandStatus::Succeeded,
    );
    let text = input.text();
    assert_eq!(
        text,
        format!(
            "{header}\n[input.schemes.Gamepad]\nrequires = [\"Gamepad\"]\ndefault = true\n\n\
             [input.schemes.Touch]\nrequires = [\"TouchScreen\"]\n"
        )
    );
    assert_eq!(
        runtime_schemes(&text),
        vec![
            scheme("Gamepad", &["Gamepad"], true),
            scheme("Touch", &["TouchScreen"], false),
        ]
    );
    assert_eq!(input.row("schemes[0].name").as_deref(), Some("Gamepad"));
    assert_eq!(input.row("schemes[0].default").as_deref(), Some("true"));

    // Removing a scheme that is not the default leaves the default alone.
    assert_status(
        &input.set("schemes[1].name", " "),
        EditorCommandStatus::Succeeded,
    );
    let text = input.text();
    assert_eq!(
        text,
        format!("{header}\n[input.schemes.Gamepad]\nrequires = [\"Gamepad\"]\ndefault = true\n")
    );

    // A scheme keeps its name: its id and the bindings that use it hang on
    // the name.
    assert_status(
        &input.set("schemes[0].name", "Pad"),
        EditorCommandStatus::Failed,
    );
    assert_eq!(input.text(), text);

    // Without schemes, none is the default.
    assert_status(
        &input.set("schemes[0].name", ""),
        EditorCommandStatus::Succeeded,
    );
    assert_eq!(input.text(), header);

    input.undo();
    input.undo();
    input.undo();
    assert_eq!(input.text(), three);
}

#[test]
fn moving_a_scheme_changes_its_declared_order() {
    let three = format!("{INPUT}\n[input.schemes.Touch]\nrequires = [\"TouchScreen\"]\n");
    let mut input = input(&three);

    assert_status(
        &input.set("schemes[2].position", "0"),
        EditorCommandStatus::Succeeded,
    );
    let text = input.text();
    assert_eq!(
        text,
        "type = \"InputSettings\"\nlog_capacity = 120\n\n\
         [input.schemes.Touch]\nrequires = [\"TouchScreen\"]\n\n\
         # Keyboard and mouse share one scheme.\n\
         [input.schemes.KeyboardMouse]\nrequires = [\"Keyboard\", \"Mouse\"]\ndefault = true\n\n\
         [input.schemes.Gamepad]\nrequires = [\"Gamepad\"]\n"
    );
    assert_eq!(
        runtime_schemes(&text),
        vec![
            scheme("Touch", &["TouchScreen"], false),
            scheme("KeyboardMouse", &["Keyboard", "Mouse"], true),
            scheme("Gamepad", &["Gamepad"], false),
        ]
    );
    assert_eq!(input.row("schemes[0].name").as_deref(), Some("Touch"));

    assert_status(
        &input.set("schemes[1].position", "1"),
        EditorCommandStatus::NoOp,
    );
    assert_status(
        &input.set("schemes[0].position", "3"),
        EditorCommandStatus::Failed,
    );
    assert_status(
        &input.set("schemes[0].position", "2"),
        EditorCommandStatus::Succeeded,
    );
    assert_eq!(input.text(), three);

    input.undo();
    assert_eq!(input.text(), text);
    input.undo();
    assert_eq!(input.text(), three);
}
