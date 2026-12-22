use super::*;
use crate::play_plan::LaunchTextError;

fn plan_error(toml: &str) -> ManifestError {
    ProjectManifest::from_toml(&with_engine_packages(toml)).unwrap_err()
}

#[test]
fn plans_parse_by_name_and_default_to_none() {
    assert!(parse_test_manifest("").plans.is_empty());

    let manifest = parse_test_manifest(
        r#"
[[plans.versus.instance]]
name = "server"
role = "server"
launch = { "net.listen" = "quic://127.0.0.1:0" }

[[plans.versus.instance]]
name = "client"
count = 2
launch = { "net.connect" = "{server:net.bound.quic}" }

[[plans.solo.instance]]
name = "client"
"#,
    );
    assert_eq!(manifest.plans.keys().collect::<Vec<_>>(), ["solo", "versus"]);
    let resolved = manifest.plans["versus"].resolve().unwrap();
    let names: Vec<_> = resolved.instances().iter().map(|instance| instance.name()).collect();
    assert_eq!(names, ["server", "client-1", "client-2"]);
}

#[test]
fn plan_names_follow_the_instance_name_rule() {
    for (name, expected) in [
        ("Versus", PlayNameError::Malformed),
        ("2v2", PlayNameError::Malformed),
        ("a--b", PlayNameError::Malformed),
        ("session", PlayNameError::Reserved),
    ] {
        let error = plan_error(&format!("[[plans.{name}.instance]]\nname = \"client\"\n"));
        assert!(
            matches!(
                &error,
                ManifestError::InvalidPlayPlanName { plan, source } if plan == name && *source == expected
            ),
            "{error}"
        );
        assert!(
            error.to_string().contains(&format!("the play plan name '{name}'")),
            "{error}"
        );
    }
}

#[test]
fn a_wrong_plan_is_refused_by_plan_instance_and_problem() {
    let error = plan_error(
        r#"
[[plans.solo.instance]]
name = "client"

[[plans.versus.instance]]
name = "server"

[[plans.versus.instance]]
name = "client"
launch = { "net.connect" = "{server:net.bound.quic" }
"#,
    );
    let ManifestError::InvalidPlayPlan { plan, source } = &error else {
        panic!("{error}");
    };
    assert_eq!(plan, "versus");
    assert_eq!(
        **source,
        PlayPlanError::InvalidLaunchText {
            instance: "client".to_owned(),
            key: "net.connect".to_owned(),
            source: LaunchTextError::UnclosedBrace,
        }
    );
    assert_eq!(
        error.to_string(),
        "invalid play plan 'versus': instance 'client' has an invalid launch value 'net.connect': \
         a '{' is never closed; close the reference with '}', or write '{{' for a literal brace"
    );
}

#[test]
fn an_empty_plan_is_refused() {
    let error = plan_error("[plans.versus]\n");
    assert!(
        matches!(&error, ManifestError::InvalidPlayPlan { plan, source }
            if plan == "versus" && **source == PlayPlanError::NoInstances),
        "{error}"
    );
}

#[test]
fn a_mistake_in_an_instance_table_is_refused_with_its_plan() {
    for (instance, problem) in [
        ("name = \"client\"\nafter = \"server\"", "unknown field `after`"),
        ("name = \"client\"\ncount = \"two\"", "invalid type: string \"two\""),
        ("count = 2", "missing field `name`"),
    ] {
        let error = plan_error(&format!(
            "[[plans.solo.instance]]\nname = \"client\"\n\n\
             [[plans.versus.instance]]\nname = \"server\"\n\n\
             [[plans.versus.instance]]\n{instance}\n"
        ));
        assert!(matches!(error, ManifestError::Parse(_)), "{error}");
        let error = error.to_string();
        assert!(error.contains(problem), "{error}");
        assert!(error.contains("plans.versus.instance"), "{error}");
    }
}
