use super::*;

const DISPATCH: &str = r#"
fn dispatch(mut args: Vec<String>) {
    let Some(command) = args.first().cloned() else { return; };
    args.remove(0);
    match command.as_str() {
        "inspect" => {},
        "stage" => {
            std::process::Command::new("cargo")
                .args(["build", "-p", "fixture", "--target-dir", "target/vector-writer"])
                .status().unwrap();
        },
        other => { let _ = other; },
    }
}
"#;
const MAIN: &str = r#"
use std::env;
fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    dispatch(args);
}
"#;

fn writes_vector_bin(effects: &Effects) -> bool {
    effects
        .writes
        .iter()
        .any(|(slot, _)| slot.folder == "target/vector-writer" && slot.bin == "tool")
}

#[test]
fn collected_process_arguments_reach_only_the_proven_helper_arm() {
    let known = fixture("", &format!("{MAIN}{DISPATCH}"), &[], None);
    let steps = [
        step("inspect", LINUX, &["target/private/debug/tool", "inspect"]),
        step("stage", LINUX, &["target/private/debug/tool", "stage"]),
        step("unknown", LINUX, &["target/private/debug/tool"]),
        step(
            "later",
            LINUX,
            &["target/private/debug/tool", "other", "inspect"],
        ),
    ];
    let effects = known.effects(&steps);
    assert!(!writes_vector_bin(&effects[0]), "{:?}", effects[0].writes);
    assert!(effects[1..].iter().all(writes_vector_bin));
    let consumer = step(
        "consumer",
        LINUX,
        &["target/vector-writer/debug/tool", "inspect"],
    );
    assert!(known
        .findings(&[steps[1].clone(), consumer], true)
        .contains(&"consumer and stage: target/vector-writer/debug/tool".to_owned()));

    let changed = DISPATCH.replace("let Some(command)", "args.remove(0); let Some(command)");
    let shadowed = DISPATCH.replace("let Some(command)", "let args = std::iter::once(String::from(\"stage\")).collect::<Vec<_>>(); let Some(command)");
    let guarded = DISPATCH.replace(
        "\"inspect\" =>",
        "\"inspect\" if std::env::var_os(\"ALLOW\").is_some() =>",
    );
    let configured_main = MAIN.replace(
        "dispatch(args);",
        "dispatch(args); dispatch(configuration());",
    )
        + "fn configuration() -> Vec<String> { std::env::args().skip(2).collect() }";
    let unknown_main = MAIN.replace(
        "env::args().skip(1)",
        "std::iter::once(std::env::var(\"MODE\").unwrap_or_default())",
    );
    let escaped_main = MAIN.replace(
        "dispatch(args);",
        "dispatch(args); let callback: fn(Vec<String>) = dispatch; callback(configuration());",
    )
        + "fn configuration() -> Vec<String> { std::env::args().skip(2).collect() }";
    let cases = [
        ("changed", format!("{MAIN}{changed}")),
        ("shadowed", format!("{MAIN}{shadowed}")),
        ("guarded", format!("{MAIN}{guarded}")),
        ("configured", format!("{configured_main}{DISPATCH}")),
        ("unknown", format!("{unknown_main}{DISPATCH}")),
        ("escaped", format!("{escaped_main}{DISPATCH}")),
    ];
    for (name, main) in cases {
        let fixture = fixture("", &main, &[], None);
        let step = step(
            name,
            LINUX,
            &["target/private/debug/tool", "inspect", "stage"],
        );
        let effects = fixture.effects(&[step]);
        assert!(
            writes_vector_bin(&effects[0]),
            "{name}: {:?}",
            effects[0].writes
        );
    }
}

#[test]
fn test_context_callers_do_not_inherit_a_runtime_only_argument_proof() {
    let mapped = fixture(
        "",
        r#"
struct String;
impl String {
    fn as_str(_: &std::string::String) -> &'static str { "stage" }
}
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.first().map(String::as_str) {
        Some("inspect") => {},
        _ => { std::process::Command::new("cargo")
            .args(["build", "-p", "fixture", "--target-dir", "target/vector-writer"])
            .status().unwrap(); },
    }
}
"#,
        &[],
        None,
    );
    let mapped_effects = mapped.effects(&[step(
        "mapped",
        LINUX,
        &["target/private/debug/tool", "inspect"],
    )]);
    assert!(
        writes_vector_bin(&mapped_effects[0]),
        "custom String mapping must remain conservative"
    );
    let main = MAIN.replace(
        "dispatch(args);",
        "dispatch(args); #[cfg(test)] configured();",
    ) + DISPATCH
        + r#"
#[cfg(test)]
fn configured() { dispatch(std::iter::once(String::from("stage")).collect()); }
"#;
    let mut fixture = fixture("", &main, &[("custom", &main)], None);
    let target = fixture
        .inventory
        .packages
        .get_mut("fixture")
        .unwrap()
        .targets
        .iter_mut()
        .find(|target| target.name == "custom")
        .unwrap();
    target.kind = InventoryKind::CustomHarness;
    target.uses_libtest_harness = false;
    let runtime = step("runtime", LINUX, &["target/private/debug/tool", "inspect"]);
    let effects = fixture.effects(std::slice::from_ref(&runtime));
    assert!(!writes_vector_bin(&effects[0]), "{:?}", effects[0].writes);
    let krate = fixture
        .analysis
        .krate(
            "fixture",
            super::super::super::reach::Target::Test("custom"),
        )
        .unwrap();
    let custom_sites = fixture.analysis.main(krate, &owned(&["inspect"]));
    assert!(custom_sites.iter().any(|site| matches!(site,
        super::super::super::sites::Site::Cargo(cargo)
        if cargo.bins.contains("tool") && matches!(&cargo.folder,
            super::super::super::sites::SiteFolder::Under(folders) if folders.contains("target/vector-writer")))));
    let again = fixture.effects(&[runtime]);
    assert!(!writes_vector_bin(&again[0]));
}
