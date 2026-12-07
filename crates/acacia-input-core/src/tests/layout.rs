use super::*;
use crate::DeviceId;
use crate::provider::ControlInfo;
use crate::types::ControlBindingKind;

fn gamepad_files() -> Vec<LayoutFile> {
    vec![
        LayoutFile {
            name: "Gamepad".to_owned(),
            extends: None,
            controls: vec![
                LayoutControl {
                    name: "South".to_owned(),
                    value: LayoutValue::Button,
                    usages: vec!["Submit".to_owned()],
                },
                LayoutControl {
                    name: "LeftStick".to_owned(),
                    value: LayoutValue::Vector2,
                    usages: Vec::new(),
                },
            ],
        },
        LayoutFile {
            name: "DualSense".to_owned(),
            extends: Some("Gamepad".to_owned()),
            controls: vec![LayoutControl {
                name: "Touchpad".to_owned(),
                value: LayoutValue::Button,
                usages: Vec::new(),
            }],
        },
    ]
}

#[test]
fn layout_table_lookup_inheritance_controls_and_declaration_errors() {
    let table = LayoutTable::new(gamepad_files()).expect("valid layout hierarchy");
    assert!(table.get("Missing").is_none());
    let pad = table.get("DualSense").expect("DualSense exists");
    assert_eq!(pad.control("Touchpad").unwrap().path(), "DualSense/Touchpad");
    assert_eq!(pad.control("South").unwrap().path(), "Gamepad/South");
    assert!(pad.control("Missing").is_none());

    let device = DeviceInfo {
        id: DeviceId(1),
        layout: "DualSense".into(),
        name: "Pad".to_owned(),
        platform_user: None,
        controls: vec![
            ControlInfo {
                name: "South".into(),
                binding_kind: ControlBindingKind::Button,
                value_type: ActionValueType::Button,
            },
            ControlInfo {
                name: "LeftStick".into(),
                binding_kind: ControlBindingKind::Vector2,
                value_type: ActionValueType::Vector2,
            },
            ControlInfo {
                name: "Touchpad".into(),
                binding_kind: ControlBindingKind::Button,
                value_type: ActionValueType::Button,
            },
        ],
    };
    assert!(pad.declaration_errors(&device).is_empty());

    let mut bad = device;
    bad.controls[2].value_type = ActionValueType::Axis;
    let errors = pad.declaration_errors(&bad);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("DualSense/Touchpad"));
}

#[test]
fn layout_table_rejects_cycles_preserving_exact_ring() {
    let err = LayoutTable::new(vec![
        LayoutFile {
            name: "A".to_owned(),
            extends: Some("B".to_owned()),
            controls: Vec::new(),
        },
        LayoutFile {
            name: "B".to_owned(),
            extends: Some("A".to_owned()),
            controls: Vec::new(),
        },
    ])
    .expect_err("cycle must fail");
    assert_eq!(err, LayoutError::Cycle(vec!["A".into(), "B".into(), "A".into()]));
}
