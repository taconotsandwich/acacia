use super::*;
use crate::injection::controls::{GAMEPAD_AXES, GAMEPAD_BUTTONS};
use crate::layout::{LayoutError, LayoutFile, LayoutValue};
use crate::raw::KEY_NAMES;

const DUALSENSE: &str = r#"
type = "InputDeviceLayoutAsset"
name = "DualSense"
extends = "Gamepad"

[[controls]]
name = "Touchpad"
value = "vector2"

[[controls]]
name = "TouchpadPress"
value = "button"
usages = ["Menu"]
"#;

fn layout(name: &str, extends: Option<&str>) -> LayoutFile {
    LayoutFile {
        name: name.into(),
        extends: extends.map(Into::into),
        controls: Vec::new(),
    }
}

fn names(table: &LayoutTable, layout: &str) -> Vec<String> {
    table
        .get(layout)
        .unwrap()
        .controls()
        .iter()
        .map(|resolved| resolved.control.name.clone())
        .collect()
}

#[test]
fn builtin_layouts_name_every_engine_control() {
    let table = builtin_layouts();

    assert_eq!(names(&table, "Keyboard"), KEY_NAMES);
    let keyboard = table.get("Keyboard").unwrap();
    assert!(
        keyboard
            .controls()
            .iter()
            .all(|resolved| resolved.control.value == LayoutValue::Button)
    );
    let gamepad = names(&table, "Gamepad");
    for control in GAMEPAD_BUTTONS.iter().chain(GAMEPAD_AXES) {
        assert!(gamepad.iter().any(|name| name == control), "{control}");
    }
    for control in [
        "LeftButton",
        "RightButton",
        "MiddleButton",
        "Position",
        "Delta",
    ] {
        assert!(
            table.control(&format!("Mouse/{control}")).is_some(),
            "{control}"
        );
    }
    for finger in 0..crate::raw::touch::MAX_FINGERS {
        for control in ["Position", "Delta", "Pressure", "Radius", "Phase"] {
            let path = format!("TouchScreen/Finger{finger}/{control}");
            assert!(table.control(&path).is_some(), "{path}");
        }
    }
}

#[test]
fn dualsense_layout_inherits_gamepad_controls_and_usages() {
    let table = builtin_layouts()
        .with([LayoutFile::parse(DUALSENSE).unwrap()])
        .unwrap();
    let dualsense = table.get("DualSense").unwrap();

    assert_eq!(dualsense.base().map(|base| base.name()), Some("Gamepad"));
    assert!(dualsense.is("Gamepad"));
    assert!(table.is("DualSense", "Gamepad"));
    assert!(!table.is("Gamepad", "DualSense"));
    let south = dualsense.control("South").unwrap();
    assert_eq!(south.path(), "Gamepad/South");
    assert_eq!(
        dualsense.control("Touchpad").unwrap().path(),
        "DualSense/Touchpad"
    );
    assert_eq!(
        dualsense.controls().len(),
        names(&table, "Gamepad").len() + 2
    );
    assert_eq!(dualsense.usage("Submit").unwrap().path(), "Gamepad/South");
    assert_eq!(
        dualsense.usage("Menu").unwrap().path(),
        "DualSense/TouchpadPress"
    );
    assert_eq!(
        table.get("Gamepad").unwrap().usage("Menu").unwrap().path(),
        "Gamepad/Start"
    );
    assert_eq!(table.control("DualSense/South"), None);
}

#[test]
fn layout_cycle_is_a_load_error() {
    let error = LayoutTable::new(vec![
        layout("A", Some("B")),
        layout("B", Some("C")),
        layout("C", Some("A")),
    ])
    .unwrap_err();

    assert_eq!(
        error,
        LayoutError::Cycle(vec!["A".into(), "B".into(), "C".into(), "A".into()])
    );
}

#[test]
fn unknown_base_and_redeclared_control_are_load_errors() {
    assert_eq!(
        LayoutTable::new(vec![layout("DualSense", Some("Gamepad"))]).unwrap_err(),
        LayoutError::UnknownBase {
            layout: "DualSense".into(),
            base: "Gamepad".into(),
        }
    );
    let redeclared = LayoutFile::parse(
        "type = \"InputDeviceLayoutAsset\"\nname = \"Pad\"\nextends = \"Gamepad\"\n\
         controls = [{ name = \"South\", value = \"button\" }]\n",
    )
    .unwrap();
    assert_eq!(
        builtin_layouts().with([redeclared]).unwrap_err(),
        LayoutError::DuplicateControl {
            layout: "Pad".into(),
            control: "South".into(),
        }
    );
}

#[test]
fn layout_sources_require_the_canonical_asset_type() {
    let body = "name = \"ProviderPad\"\ncontrols = [{ name = \"Paddle\", value = \"button\" }]\n";
    assert!(LayoutFile::parse(body).is_err());
    assert!(LayoutFile::parse(&format!("type = \"OtherAsset\"\n{body}")).is_err());
    let layout = LayoutFile::parse(&format!("type = \"InputDeviceLayoutAsset\"\n{body}")).unwrap();
    assert_eq!(layout.name, "ProviderPad");
    assert_eq!(layout.controls[0].name, "Paddle");
}
