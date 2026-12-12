use super::*;

#[test]
fn parses_build_profile_without_template_metadata() {
    let profile = parse_editor_build_profile(
        &format!(
            r#"
        schema = {EDITOR_BUILD_PROFILE_SCHEMA}
        id = "core"
        name = "Core"
        packages = []
        "#
        ),
        "core.toml",
    )
    .unwrap();

    assert_eq!(profile.id, "core");
}

#[test]
fn rejects_an_unsupported_profile_schema() {
    let unsupported = EDITOR_BUILD_PROFILE_SCHEMA + 1;
    let text = format!("schema = {unsupported}\nid = \"core\"\nname = \"Core\"\npackages = []\n");
    assert!(matches!(
        parse_editor_build_profile(&text, "core.toml"),
        Err(EditorBuildProfileError::UnsupportedSchema { actual, expected: EDITOR_BUILD_PROFILE_SCHEMA, .. })
            if actual == unsupported
    ));
}

#[test]
fn rejects_template_metadata() {
    assert!(
        parse_editor_build_profile(
            &format!(
                r#"
        schema = {EDITOR_BUILD_PROFILE_SCHEMA}
        id = "3d"
        name = "3D Editor"
        packages = []

        [template]
        label = "3D"
        order = 0
        "#
            ),
            "3d.toml",
        )
        .is_err()
    );
}

#[test]
fn rejects_empty_and_non_identifier_editor_profile_ids() {
    for invalid in ["", "bad id", "core/1"] {
        assert!(matches!(
            load_bundled_editor_build_profile(invalid),
            Err(EditorBuildProfileError::InvalidId(ref actual)) if actual == invalid
        ));
        let schema = EDITOR_BUILD_PROFILE_SCHEMA;
        let toml = format!("schema = {schema}\nid = {invalid:?}\nname = \"Bad\"\npackages = []\n");
        assert!(matches!(
            parse_editor_build_profile(&toml, "bad.toml"),
            Err(EditorBuildProfileError::InvalidId(ref actual)) if actual == invalid
        ));
    }
}
