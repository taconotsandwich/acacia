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
