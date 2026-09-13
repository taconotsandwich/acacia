use std::collections::BTreeMap;

use acacia_editor_protocol::routes::api;

use super::*;

fn create_request() -> EditorHostRequest {
    EditorHostRequest::new(api::LAUNCHER_LAUNCHER_CREATE_PROJECT)
}

fn error_message(request: EditorHostRequest) -> String {
    LauncherProjectCommand::parse(LauncherRoute::LauncherLauncherCreateProject, &request)
        .expect_err("malformed options must be rejected")
        .error
        .expect("error response")
        .message
}

#[test]
fn create_path_and_options_parse_to_the_same_command() {
    let expected = LauncherProjectCommand::Create {
        path: PathBuf::from("/work/games/forest"),
        template_id: Some("sample-core".to_string()),
    };
    let direct = create_request()
        .with_argument("path", "/work/games/forest".into())
        .with_argument(
            "options",
            EditorHostValue::Object(BTreeMap::from([(
                "templateId".to_string(),
                "sample-core".into(),
            )])),
        );
    let composed = create_request().with_argument(
        "options",
        EditorHostValue::Object(BTreeMap::from([
            ("name".to_string(), "forest".into()),
            ("location".to_string(), "/work/games".into()),
            ("templateId".to_string(), "sample-core".into()),
        ])),
    );

    assert_eq!(
        LauncherProjectCommand::parse(LauncherRoute::LauncherLauncherCreateProject, &direct,),
        Ok(expected.clone())
    );
    assert_eq!(
        LauncherProjectCommand::parse(LauncherRoute::LauncherLauncherCreateProject, &composed,),
        Ok(expected)
    );
}

#[test]
fn create_rejects_malformed_option_shapes() {
    let cases = [
        (
            create_request().with_argument("options", "not-an-object".into()),
            "requires 'options' to be an object",
        ),
        (
            create_request()
                .with_argument("path", "/work/games/forest".into())
                .with_argument(
                    "options",
                    EditorHostValue::Object(BTreeMap::from([(
                        "templateId".to_string(),
                        7_u64.into(),
                    )])),
                ),
            "requires options.templateId to be a string",
        ),
        (
            create_request().with_argument(
                "options",
                EditorHostValue::Object(BTreeMap::from([(
                    "location".to_string(),
                    "/work/games".into(),
                )])),
            ),
            "requires options.name",
        ),
        (
            create_request().with_argument(
                "options",
                EditorHostValue::Object(BTreeMap::from([
                    ("name".to_string(), "forest".into()),
                    ("location".to_string(), false.into()),
                ])),
            ),
            "requires options.location",
        ),
    ];

    for (request, expected) in cases {
        assert!(error_message(request).contains(expected));
    }
}

#[test]
fn create_rejects_a_non_string_path_instead_of_falling_back_to_options() {
    let request = create_request()
        .with_argument("path", 7_u64.into())
        .with_argument(
            "options",
            EditorHostValue::Object(BTreeMap::from([
                ("name".to_string(), "forest".into()),
                ("location".to_string(), "/work/games".into()),
            ])),
        );

    assert!(error_message(request).contains("requires string argument 'path'"));
}
