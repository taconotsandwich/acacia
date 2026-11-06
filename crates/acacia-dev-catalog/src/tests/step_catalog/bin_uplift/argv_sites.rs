use super::*;

#[test]
fn known_arguments_select_sites_and_unknown_arguments_keep_the_union() {
    let main = r#"
fn main() {
    let command = std::env::args().nth(1).unwrap_or_default();
    match command.as_str() {
        "inspect" => {},
        "run" => {
            std::process::Command::new("cargo")
                .args(["build", "-p", "fixture"])
                .status()
                .unwrap();
        },
        _ => {},
    }
}
"#;
    let fixture = fixture("", main, &[], None);
    let steps = [
        step("inspect", LINUX, &["target/private/debug/tool", "inspect"]),
        step("run", LINUX, &["target/private/debug/tool", "run"]),
        step("unknown", LINUX, &["target/private/debug/tool"]),
        step(
            "later-word",
            LINUX,
            &["target/private/debug/tool", "other", "inspect"],
        ),
    ];
    let effects = fixture.effects(&steps);
    assert!(effects[0].writes.is_empty(), "{:?}", effects[0].writes);
    for effects in &effects[1..] {
        assert_eq!(
            effects
                .writes
                .iter()
                .map(|(slot, _)| slot.to_string())
                .collect::<Vec<_>>(),
            ["target/debug/tool"]
        );
    }
    // The same Analysis serves every invocation: other contexts must not
    // replace the cached result of the known nonbuilding command.
    let again = fixture.effects(&steps[..1]);
    assert!(again[0].writes.is_empty(), "{:?}", again[0].writes);
}

#[test]
fn unrelated_guarded_mutable_and_shadowed_matches_keep_real_writers() {
    let build = r#"std::process::Command::new("cargo")
        .args(["build", "-p", "fixture"]).status().unwrap();"#;
    let body = |setup: &str, pattern: &str| {
        format!(
            "fn main() {{ match std::env::args().nth(1).as_deref() {{ Some(\"inspect\") => {{}}, _ => {{}} }} {setup} match command.as_str() {{ {pattern} => {{}}, _ => {{ {build} }} }} }}"
        )
    };
    let argument = "let command = std::env::args().nth(1).unwrap_or_default();";
    let cases = [
        (
            "state",
            body(
                "let command = std::env::var(\"MODE\").unwrap_or_default();",
                "\"inspect\"",
            ),
        ),
        (
            "guarded",
            body(
                argument,
                "\"inspect\" if std::env::var_os(\"ALLOW\").is_some()",
            ),
        ),
        (
            "mutable",
            body(
                "let mut command = std::env::args().nth(1).unwrap_or_default(); command = std::env::var(\"MODE\").unwrap_or_default();",
                "\"inspect\"",
            ),
        ),
        (
            "shadowed",
            body(
                "let command = std::env::args().nth(1).unwrap_or_default(); let command = std::env::var(\"MODE\").unwrap_or_default();",
                "\"inspect\"",
            ),
        ),
        (
            "unsupported",
            format!(
                "{} fn chosen() -> String {{ std::env::var(\"MODE\").unwrap_or_default() }}",
                body("let command = chosen();", "\"inspect\"")
            ),
        ),
    ];
    for (name, main) in cases {
        let fixture = fixture("", &main, &[], None);
        let steps = [
            step(name, LINUX, &["target/private/debug/tool", "inspect"]),
            step("consumer", LINUX, &["target/debug/tool", "inspect"]),
        ];
        let effects = fixture.effects(&steps);
        assert!(
            effects[0]
                .writes
                .iter()
                .any(|(slot, _)| slot.to_string() == "target/debug/tool"),
            "{name}: {:?}",
            effects[0]
        );
        assert!(
            findings(&steps, &effects, true)
                .contains(&format!("consumer and {name}: target/debug/tool")),
            "{name}"
        );
    }
}

#[path = "argv_vectors.rs"]
mod argv_vectors;
