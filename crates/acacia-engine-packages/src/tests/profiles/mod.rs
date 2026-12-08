use super::*;

#[test]
fn parses_build_profile_without_template_metadata() {
    let profile = parse_editor_build_profile(
        r#"
        schema = 1
        id = "core"
        name = "Core"
        packages = []
        "#,
        "core.toml",
    )
    .unwrap();

    assert_eq!(profile.id, "core");
}

#[test]
fn rejects_template_metadata() {
    assert!(
        parse_editor_build_profile(
            r#"
        schema = 1
        id = "3d"
        name = "3D Editor"
        packages = []

        [template]
        label = "3D"
        order = 0
        "#,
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
        let toml = format!("schema = 1\nid = {invalid:?}\nname = \"Bad\"\npackages = []\n");
        assert!(matches!(
            parse_editor_build_profile(&toml, "bad.toml"),
            Err(EditorBuildProfileError::InvalidId(ref actual)) if actual == invalid
        ));
    }
}
