    #[test]
    fn action_value_type_can_be_declared_separately_from_action_type() {
        let toml = r#"
[input]

[valueTypes.HandJoint]
fields = [
  { name = "Position", type = "Vector3" },
  { name = "Rotation", type = "Quaternion" },
]

[input.maps.Debug.actions.HandPose]
type = "PassThrough"
value = "Pose"

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Debug").unwrap();
        let hand_pose = map.actions.get("HandPose").unwrap();
        let custom_joint = map.actions.get("CustomJoint").unwrap();

        assert_eq!(hand_pose.action_type, ActionType::PassThrough);
        assert_eq!(hand_pose.value_type, ActionValueType::Pose);
        assert_eq!(
            custom_joint.value_type,
            ActionValueType::Custom("HandJoint".to_string())
        );
        let schema = map_set
            .custom_value_schema(custom_value_type_id("HandJoint"))
            .expect("HandJoint schema should be registered");
        assert_eq!(schema.payload_size, 28);
        assert_eq!(schema.actuation, CustomValueActuation::PayloadNonEmpty);
    }

    #[test]
    fn custom_value_type_presence_actuation_is_parsed() {
        let toml = r#"
[input]

[valueTypes.Marker]
actuation = "presence"

[input.maps.Debug.actions.Marker]
type = "PassThrough"
value = "Marker"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();
        let schema = map_set
            .custom_value_schema(custom_value_type_id("Marker"))
            .expect("Marker schema should be registered");

        assert_eq!(schema.payload_size, 0);
        assert_eq!(schema.actuation, CustomValueActuation::Presence);
    }

    #[test]
    fn custom_value_type_field_actuation_is_parsed() {
        let toml = r#"
[input]

[valueTypes.HandJoint]
actuation = { field = "Tracked", equals = true }
fields = [
  { name = "Position", type = "Vector3" },
  { name = "Tracked", type = "Button" },
]

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();
        let schema = map_set
            .custom_value_schema(custom_value_type_id("HandJoint"))
            .expect("HandJoint schema should be registered");

        assert_eq!(
            schema.actuation,
            CustomValueActuation::Field {
                name: "Tracked".to_string(),
                mode: CustomValueActuationMode::BoolEquals(true),
            }
        );
    }

    #[test]
    fn custom_value_type_threshold_actuation_is_parsed() {
        let toml = r#"
[input]

[valueTypes.Grip]
actuation = { field = "Pressure", mode = "threshold", threshold = 0.5 }
fields = [
  { name = "Pressure", type = "Axis" },
]

[input.maps.Debug.actions.Grip]
type = "PassThrough"
value = "Grip"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();
        let schema = map_set
            .custom_value_schema(custom_value_type_id("Grip"))
            .expect("Grip schema should be registered");

        assert_eq!(
            schema.actuation,
            CustomValueActuation::Field {
                name: "Pressure".to_string(),
                mode: CustomValueActuationMode::Threshold(0.5),
            }
        );
    }

    #[test]
    fn custom_value_type_threshold_actuation_rejects_bool_field() {
        let toml = r#"
[input]

[valueTypes.HandJoint]
actuation = { field = "Tracked", mode = "threshold", threshold = 0.5 }
fields = [
  { name = "Tracked", type = "Button" },
]

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::InvalidValueActuation(_))),
            "expected InvalidValueActuation"
        );
    }

    #[test]
    fn custom_value_type_threshold_actuation_requires_threshold() {
        let toml = r#"
[input]

[valueTypes.Grip]
actuation = { field = "Pressure", mode = "threshold" }
fields = [
  { name = "Pressure", type = "Axis" },
]

[input.maps.Debug.actions.Grip]
type = "PassThrough"
value = "Grip"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::InvalidValueActuation(_))),
            "expected InvalidValueActuation"
        );
    }

    #[test]
    fn custom_value_type_without_schema_returns_error() {
        let toml = r#"
[input]

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::UnknownValueType(_))),
            "expected UnknownValueType"
        );
    }

    #[test]
    fn custom_value_schema_rejects_noncanonical_tokens() {
        for field_type in ["bool", "Boolean", "float", "Single", "int", "InputPose"] {
            assert_eq!(normalize_value_field_type(field_type), None, "{field_type}");
        }

        let fields = Vec::new();
        for actuation in [
            "PayloadNonEmpty",
            "payloadNonEmpty",
            "payload",
            "Presence",
            "None",
        ] {
            let value = TomlValueActuation::Named(actuation.to_string());
            assert!(
                parse_value_actuation(Some(&value), &fields).is_err(),
                "{actuation}"
            );
        }
    }

    #[test]
    fn from_asset_toml_registers_top_level_value_types() {
        let toml = r#"
[valueTypes.HandJoint]
fields = [
  { name = "Position", type = "Vector3" },
  { name = "Rotation", type = "Quaternion" },
]

[maps.XR.actions.LeftIndexTip]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_asset_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();
        let schema = map_set
            .custom_value_schema(custom_value_type_id("HandJoint"))
            .expect("HandJoint schema should be registered");
        assert_eq!(schema.payload_size, 28);
        assert_eq!(schema.fields[0].offset, 0);
        assert_eq!(schema.fields[1].offset, 12);
    }

    #[test]
    fn unknown_custom_field_type_returns_error() {
        let toml = r#"
[input]

[valueTypes.HandJoint]
fields = [
  { name = "Value", type = "UnknownPayload" },
]

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::UnknownValueFieldType(_))),
            "expected UnknownValueFieldType"
        );
    }

    #[test]
    fn unknown_processor_returns_error() {
        let toml = r#"
[input]

[input.maps.Player.actions.Move]
type = "Vector2"

[[input.maps.Player.actions.Move.bindings]]
path = "Gamepad/LeftStick"
processors = ["Frobnicator(1.0)"]
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::ProcessorError(_))),
            "expected ProcessorError"
        );
    }

    #[test]
    fn parse_one_modifier_composite() {
        let toml = r#"
[input]

[input.maps.Editor.actions.Save]
type = "Button"

[[input.maps.Editor.actions.Save.bindings]]
composite = "OneModifier"

[input.maps.Editor.actions.Save.bindings.parts]
modifier = "Keyboard/LeftCtrl"
binding = "Keyboard/S"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Editor").unwrap();
        let action_def = map.actions.get("Save").unwrap();
        let bindings = map.bindings.get(&action_def.action_id).unwrap();
        assert_eq!(bindings.len(), 1);
        match &bindings[0].source {
            BindingSource::Composite(CompositeBinding::OneModifier { modifier, binding }) => {
                assert_eq!(modifier, "Keyboard/LeftCtrl");
                assert_eq!(binding, "Keyboard/S");
            }
            other => panic!("expected OneModifier composite, got {other:?}"),
        }
    }

    #[test]
    fn parse_two_modifier_composite() {
        let toml = r#"
[input]

[input.maps.Editor.actions.SaveAs]
type = "Button"

[[input.maps.Editor.actions.SaveAs.bindings]]
composite = "TwoModifier"

[input.maps.Editor.actions.SaveAs.bindings.parts]
modifier1 = "Keyboard/LeftCtrl"
modifier2 = "Keyboard/LeftShift"
binding = "Keyboard/S"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Editor").unwrap();
        let action_def = map.actions.get("SaveAs").unwrap();
        let bindings = map.bindings.get(&action_def.action_id).unwrap();
        assert_eq!(bindings.len(), 1);
        match &bindings[0].source {
            BindingSource::Composite(CompositeBinding::TwoModifier {
                modifier1,
                modifier2,
                binding,
            }) => {
                assert_eq!(modifier1, "Keyboard/LeftCtrl");
                assert_eq!(modifier2, "Keyboard/LeftShift");
                assert_eq!(binding, "Keyboard/S");
            }
            other => panic!("expected TwoModifier composite, got {other:?}"),
        }
    }
