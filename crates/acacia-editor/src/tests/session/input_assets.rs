use super::*;
use crate::project::InputRenameTarget;
use acacia_input::config::InputConfig;
use acacia_input::{ActionId, ControlPathInterner, MapId};

const CONTROLS_PATH: &str = "assets/input/controls.acaciadata";

const CONTROLS: &str = r#"type = "InputActionMapAsset"

# Moving and jumping.
[maps.Gameplay]
default = true

[maps.Gameplay.actions.Jump]
type = "Button"

[[maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"

[maps.Gameplay.actions.Fire]
type = "Button"

[maps.Menu.actions.Back]
type = "Button"
"#;

struct Controls {
    _temp: tempfile::TempDir,
    session: EditorSession,
    file: std::path::PathBuf,
    asset_id: String,
}

fn controls() -> Controls {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("input-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let (written, asset_id) =
        session.write_asset_bytes(CONTROLS_PATH, CONTROLS.as_bytes(), "Create controls");
    assert!(written.is_success(), "{written:?}");
    Controls {
        _temp: temp,
        session,
        file: project_dir.join(CONTROLS_PATH),
        asset_id: asset_id.unwrap().to_string(),
    }
}

impl Controls {
    fn rename(&mut self, target: InputRenameTarget<'_>, new_name: &str) -> EditorCommandResult {
        self.session.rename_input(&self.asset_id, target, new_name)
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.file).unwrap()
    }
}

/// Ids by the name the asset gives them.
type Named<T> = Vec<(String, T)>;

/// The ids the input system builds from `source`.
fn ids(source: &str) -> (Named<MapId>, Named<ActionId>) {
    let config = InputConfig::from_asset_toml(source).unwrap();
    let (set, _, _) = config.build(&mut ControlPathInterner::new()).unwrap();
    let mut maps = Vec::new();
    let mut actions = Vec::new();
    for (map_name, map) in &set.maps {
        maps.push((map_name.clone(), map.map_id));
        for (action_name, action) in &map.actions {
            actions.push((format!("{map_name}/{action_name}"), action.action_id));
        }
    }
    maps.sort_by(|a, b| a.0.cmp(&b.0));
    actions.sort_by(|a, b| a.0.cmp(&b.0));
    (maps, actions)
}

fn id_of<T: Copy>(ids: &[(String, T)], name: &str) -> T {
    ids.iter()
        .find(|(entry, _)| entry == name)
        .unwrap_or_else(|| panic!("no input entry {name}"))
        .1
}

fn action(map: &'static str, action: &'static str) -> InputRenameTarget<'static> {
    InputRenameTarget::Action { map, action }
}

#[test]
fn renaming_an_action_writes_its_old_key_as_its_id() {
    let mut controls = controls();
    let (_, before) = ids(CONTROLS);

    let renamed = controls.rename(action("Gameplay", "Jump"), "Leap");
    assert_eq!(
        renamed.status,
        EditorCommandStatus::Succeeded,
        "{renamed:?}"
    );
    let text = controls.text();
    assert_eq!(
        text,
        CONTROLS
            .replace(
                "[maps.Gameplay.actions.Jump]\ntype = \"Button\"\n",
                "[maps.Gameplay.actions.Leap]\ntype = \"Button\"\nid = \"Gameplay/Jump\"\n",
            )
            .replace(
                "[[maps.Gameplay.actions.Jump.bindings]]",
                "[[maps.Gameplay.actions.Leap.bindings]]",
            )
    );
    let (_, after) = ids(&text);
    assert_eq!(
        id_of(&after, "Gameplay/Leap"),
        id_of(&before, "Gameplay/Jump")
    );
    assert_eq!(
        id_of(&after, "Gameplay/Fire"),
        id_of(&before, "Gameplay/Fire")
    );
    let config = InputConfig::from_asset_toml(&text).unwrap();
    let (set, _, _) = config.build(&mut ControlPathInterner::new()).unwrap();
    let gameplay = &set.maps["Gameplay"];
    assert_eq!(
        gameplay.bindings[&gameplay.actions["Leap"].action_id].len(),
        1,
        "the binding moves with the action"
    );

    assert_eq!(
        controls.session.undo().status,
        EditorCommandStatus::Succeeded
    );
    assert_eq!(controls.text(), CONTROLS);
    assert_eq!(
        controls.session.redo().status,
        EditorCommandStatus::Succeeded
    );
    assert_eq!(controls.text(), text);
}

#[test]
fn renaming_a_map_keeps_its_action_ids() {
    let mut controls = controls();
    let (maps_before, actions_before) = ids(CONTROLS);

    let renamed = controls.rename(InputRenameTarget::Map("Gameplay"), "Player");
    assert_eq!(
        renamed.status,
        EditorCommandStatus::Succeeded,
        "{renamed:?}"
    );
    let player = CONTROLS
        .replace(
            "[maps.Gameplay]\ndefault = true\n",
            "[maps.Player]\ndefault = true\nid = \"Gameplay\"\n",
        )
        .replace("[maps.Gameplay.", "[maps.Player.");
    assert_eq!(controls.text(), player);
    let (maps_after, actions_after) = ids(&player);
    assert_eq!(
        id_of(&maps_after, "Player"),
        id_of(&maps_before, "Gameplay")
    );
    for name in ["Jump", "Fire"] {
        assert_eq!(
            id_of(&actions_after, &format!("Player/{name}")),
            id_of(&actions_before, &format!("Gameplay/{name}")),
            "{name}"
        );
    }
    assert_eq!(
        id_of(&actions_after, "Menu/Back"),
        id_of(&actions_before, "Menu/Back")
    );

    // A map only some of whose tables are written out gets a table of its
    // own for its id, ahead of its actions.
    let renamed = controls.rename(InputRenameTarget::Map("Menu"), "Pause");
    assert_eq!(
        renamed.status,
        EditorCommandStatus::Succeeded,
        "{renamed:?}"
    );
    let pause = player.replace(
        "[maps.Menu.actions.Back]",
        "[maps.Pause]\nid = \"Menu\"\n\n[maps.Pause.actions.Back]",
    );
    assert_eq!(controls.text(), pause);
    let (maps_after, actions_after) = ids(&pause);
    assert_eq!(id_of(&maps_after, "Pause"), id_of(&maps_before, "Menu"));
    assert_eq!(
        id_of(&actions_after, "Pause/Back"),
        id_of(&actions_before, "Menu/Back")
    );

    // A name a sibling holds is refused, and the file stays as it was.
    let taken = controls.rename(InputRenameTarget::Map("Player"), "Pause");
    assert_eq!(taken.status, EditorCommandStatus::Failed, "{taken:?}");
    let taken = controls.rename(action("Player", "Jump"), "Fire");
    assert_eq!(taken.status, EditorCommandStatus::Failed, "{taken:?}");
    let slash = controls.rename(action("Player", "Jump"), "Up/Jump");
    assert_eq!(slash.status, EditorCommandStatus::Failed, "{slash:?}");
    assert_eq!(controls.text(), pause);
}

#[test]
fn renaming_twice_keeps_the_first_id() {
    let mut controls = controls();
    let (maps_before, actions_before) = ids(CONTROLS);

    for name in ["Leap", "Hop"] {
        let renamed = controls.rename(
            action("Gameplay", if name == "Leap" { "Jump" } else { "Leap" }),
            name,
        );
        assert_eq!(
            renamed.status,
            EditorCommandStatus::Succeeded,
            "{renamed:?}"
        );
    }
    let text = controls.text();
    assert!(
        text.contains("[maps.Gameplay.actions.Hop]\ntype = \"Button\"\nid = \"Gameplay/Jump\"\n"),
        "{text}"
    );
    assert_eq!(
        id_of(&ids(&text).1, "Gameplay/Hop"),
        id_of(&actions_before, "Gameplay/Jump")
    );

    for (old, new) in [("Gameplay", "Player"), ("Player", "Hero")] {
        let renamed = controls.rename(InputRenameTarget::Map(old), new);
        assert_eq!(
            renamed.status,
            EditorCommandStatus::Succeeded,
            "{renamed:?}"
        );
    }
    let text = controls.text();
    assert!(
        text.contains("[maps.Hero]\ndefault = true\nid = \"Gameplay\"\n"),
        "{text}"
    );
    let (maps_after, _) = ids(&text);
    assert_eq!(id_of(&maps_after, "Hero"), id_of(&maps_before, "Gameplay"));

    // An action of a renamed map takes the map's key, not its new name.
    let renamed = controls.rename(action("Hero", "Fire"), "Shoot");
    assert_eq!(
        renamed.status,
        EditorCommandStatus::Succeeded,
        "{renamed:?}"
    );
    let text = controls.text();
    assert!(
        text.contains("[maps.Hero.actions.Shoot]\ntype = \"Button\"\nid = \"Gameplay/Fire\"\n"),
        "{text}"
    );
    assert_eq!(
        id_of(&ids(&text).1, "Hero/Shoot"),
        id_of(&actions_before, "Gameplay/Fire")
    );

    // Renaming to the current name changes nothing.
    let same = controls.rename(action("Hero", "Shoot"), "Shoot");
    assert_eq!(same.status, EditorCommandStatus::NoOp, "{same:?}");
    assert_eq!(controls.text(), text);
}
