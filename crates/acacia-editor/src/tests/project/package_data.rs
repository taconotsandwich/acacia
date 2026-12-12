// A package's own data type, authored by that package's editor: the Inspector
// says where it is edited, and refuses to edit or create one itself.

const AUDIO_EVENT: &str = "type = \"acacia.audio.audioevent\"\nname = \"step\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"oldest\"\n\n[instrument]\ntype = \"programmer\"\nname = \"step\"\n";

#[test]
fn an_audio_data_asset_points_at_the_audio_editor_instead_of_editing() {
    let (temp, mut state, service, asset_id, _file) = project_with_data_asset(
        Some(&data_manifest_fixture()),
        "assets/audio/step.acaciadata",
        AUDIO_EVENT,
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let hint = rows.iter().find(|f| f.group == DATA_HINT_GROUP).unwrap();
    assert!(!hint.editable);
    assert!(hint.value.contains("Audio editor"), "{}", hint.value);
    assert!(!hint.value.contains("Build Scripts"), "{}", hint.value);

    let refused = |error: EditorProjectError| {
        assert!(
            matches!(
                &error,
                EditorProjectError::PackageEditorDataType { data_type, editor: "Audio" }
                    if data_type == "acacia.audio.audioevent"
            ),
            "{error:?}"
        );
        assert!(
            error.to_string().contains("authored in the Audio editor"),
            "{error}"
        );
    };
    refused(
        set_project_asset_field_journaled(&service, &mut state, &asset_id, "bus", "SFX")
            .unwrap_err(),
    );
    refused(
        edit_project_data_fields_journaled(
            &service,
            &mut state,
            &asset_id,
            None,
            "Edit bus",
            &[DataFieldEdit::Set {
                path: "bus",
                value: "SFX",
            }],
        )
        .unwrap_err(),
    );
    refused(create_data_asset(&service, &mut state, "acacia.audio.audioevent", "Step").unwrap_err());
    let source = temp.path().join("sample-project/assets/audio/step.acaciadata");
    assert_eq!(std::fs::read_to_string(source).unwrap(), AUDIO_EVENT);
}

#[test]
fn a_type_of_a_package_without_an_editor_keeps_the_generic_answers() {
    let (_temp, mut state, service) = project_for_create(None);
    let error = create_data_asset(&service, &mut state, "acacia.physics3d.unknown", "X").unwrap_err();
    assert!(
        matches!(error, EditorProjectError::UnknownDataType(_)),
        "{error:?}"
    );
}
