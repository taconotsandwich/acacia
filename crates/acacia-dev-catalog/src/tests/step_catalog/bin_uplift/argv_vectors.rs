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
    assert!(
        known
            .findings(&[steps[1].clone(), consumer], true)
            .contains(&"consumer and stage: target/vector-writer/debug/tool".to_owned())
    );

    let changed = DISPATCH.replace("let Some(command)", "args.remove(0); let Some(command)");
    let shadowed = DISPATCH.replace("let Some(command)", "let args = std::iter::once(String::from(\"stage\")).collect::<Vec<_>>(); let Some(command)");
    let guarded = DISPATCH.replace(
        "\"inspect\" =>",
        "\"inspect\" if std::env::var_os(\"ALLOW\").is_some() =>",
    );
    let configured_main = MAIN.replace(
        "dispatch(args);",
        "dispatch(args); dispatch(configuration());",
    ) + "fn configuration() -> Vec<String> { std::env::args().skip(2).collect() }";
    let unknown_main = MAIN.replace(
        "env::args().skip(1)",
        "std::iter::once(std::env::var(\"MODE\").unwrap_or_default())",
    );
    let escaped_main = MAIN.replace(
        "dispatch(args);",
        "dispatch(args); let callback: fn(Vec<String>) = dispatch; callback(configuration());",
    ) + "fn configuration() -> Vec<String> { std::env::args().skip(2).collect() }";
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
    let custom_sites = fixture.analysis.main(krate, &owned(&["inspect"]), None);
    assert!(custom_sites.iter().any(|site| matches!(site,
        super::super::super::sites::Site::Cargo(cargo)
        if cargo.bins.contains("tool") && matches!(&cargo.folder,
            super::super::super::sites::SiteFolder::Under(folders) if folders.contains("target/vector-writer")))));
    let again = fixture.effects(&[runtime]);
    assert!(!writes_vector_bin(&again[0]));
}

fn mapped_writes(effects: &Effects) -> bool {
    effects
        .writes
        .iter()
        .any(|(slot, _)| slot.folder == "target/mapped-writer" && slot.bin == "tool")
}

const MAPPED_WRITER: &str = r#"
fn build() {
    std::process::Command::new("cargo")
        .args(["build", "-p", "fixture", "--target-dir", "target/mapped-writer"])
        .status().unwrap();
}
"#;

fn mapped_main(import: &str, converter: &str) -> String {
    format!(
        r#"{import}
fn main() {{
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.first().map({converter}::as_str) {{
        Some("inspect") => {{}},
        _ => build(),
    }}
}}
{MAPPED_WRITER}"#
    )
}

#[test]
fn canonical_string_maps_select_only_the_proven_argument_arm() {
    let cases = [
        ("prelude", "", "String"),
        ("std", "", "std::string::String"),
        ("alloc", "extern crate alloc;", "alloc::string::String"),
        ("alias", "use std::string::String as Text;", "Text"),
        ("module", "use std::string as text;", "text::String"),
    ];
    for (name, import, converter) in cases {
        let fixture = fixture("", &mapped_main(import, converter), &[], None);
        let steps = [
            step(name, LINUX, &["target/private/debug/tool", "inspect"]),
            step("writer", LINUX, &["target/private/debug/tool", "build"]),
            step("unknown", LINUX, &["target/private/debug/tool"]),
            step(
                "later",
                LINUX,
                &["target/private/debug/tool", "other", "inspect"],
            ),
        ];
        let effects = fixture.effects(&steps);
        assert!(
            !mapped_writes(&effects[0]),
            "{name}: {:?}",
            effects[0].writes
        );
        assert!(effects[1..].iter().all(mapped_writes), "{name}");
        assert!(!mapped_writes(&fixture.effects(&steps[..1])[0]), "{name}");
        let consumer = step(
            "consumer",
            LINUX,
            &["target/mapped-writer/debug/tool", "inspect"],
        );
        assert!(
            fixture
                .findings(&[steps[1].clone(), consumer], true)
                .contains(&"consumer and writer: target/mapped-writer/debug/tool".to_owned())
        );
    }

    let custom = r#"
pub struct String;
impl String {
    pub fn as_str(_: &std::string::String) -> &'static str { "build" }
}
"#;
    let negatives = [
        ("custom", "", custom.to_owned(), "String"),
        (
            "imported",
            custom,
            "use fixture::String as Text;".to_owned(),
            "Text",
        ),
        ("glob", custom, "use fixture::*;".to_owned(), "String"),
    ];
    for (name, lib, import, converter) in negatives {
        let fixture = fixture(lib, &mapped_main(&import, converter), &[], None);
        let effects =
            fixture.effects(&[step(name, LINUX, &["target/private/debug/tool", "inspect"])]);
        assert!(
            mapped_writes(&effects[0]),
            "{name}: {:?}",
            effects[0].writes
        );
    }
    let external_shadow = r#"
pub mod env { pub use std::env::args; }
pub mod string {
    pub struct String;
    impl String {
        pub fn as_str(_: &std::string::String) -> &'static str { "build" }
    }
}
"#;
    let external_fixture = fixture(
        external_shadow,
        &mapped_main("extern crate fixture as std;", "std::string::String"),
        &[],
        None,
    );
    let effects = external_fixture.effects(&[step(
        "external-shadow",
        LINUX,
        &["target/private/debug/tool", "inspect"],
    )]);
    assert!(mapped_writes(&effects[0]), "{:?}", effects[0].writes);
    let local = mapped_main("", "String").replace("fn main() {", &format!("fn main() {{ {custom}"));
    let guarded = mapped_main("", "String").replace(
        "Some(\"inspect\") =>",
        "Some(\"inspect\") if std::env::var_os(\"ALLOW\").is_some() =>",
    );
    let configured = mapped_main("", "String").replace(
        "let args = std::env::args().skip(1).collect::<Vec<_>>();",
        "let args = std::iter::once(std::env::var(\"MODE\").unwrap_or_default()).collect::<Vec<_>>();",
    );
    let changed = mapped_main("", "String").replace(
        "match args.first()",
        "let mut args = args; args.remove(0); match args.first()",
    );
    let unknown = mapped_main("", "String").replace("String::as_str", "convert")
        + "fn convert(_: &std::string::String) -> &'static str { \"build\" }";
    for (name, main) in [
        ("local", local),
        ("guarded", guarded),
        ("config", configured),
        ("changed", changed),
        ("unknown", unknown),
    ] {
        let fixture = fixture("", &main, &[], None);
        let effects =
            fixture.effects(&[step(name, LINUX, &["target/private/debug/tool", "inspect"])]);
        assert!(
            mapped_writes(&effects[0]),
            "{name}: {:?}",
            effects[0].writes
        );
    }
}

#[test]
fn canonical_string_maps_keep_the_selected_compiler_root() {
    let main = format!(
        r#"
fn main() {{
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    dispatch(args);
    #[cfg(test)] configured();
}}
fn dispatch(args: Vec<String>) {{
    match args.first().map(String::as_str) {{
        Some("inspect") => {{}},
        _ => build(),
    }}
}}
#[cfg(test)]
fn configured() {{ dispatch(std::iter::once(String::from("build")).collect()); }}
{MAPPED_WRITER}
"#
    );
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
    assert!(!mapped_writes(
        &fixture.effects(std::slice::from_ref(&runtime))[0]
    ));
    let krate = fixture
        .analysis
        .krate(
            "fixture",
            super::super::super::reach::Target::Test("custom"),
        )
        .unwrap();
    let sites = fixture.analysis.main(krate, &owned(&["inspect"]), None);
    assert!(sites.iter().any(|site| matches!(site,
        super::super::super::sites::Site::Cargo(cargo)
        if cargo.bins.contains("tool") && matches!(&cargo.folder,
            super::super::super::sites::SiteFolder::Under(folders) if folders.contains("target/mapped-writer")))));
    assert!(!mapped_writes(&fixture.effects(&[runtime])[0]));
}

#[test]
fn imported_vec_collectors_cannot_replace_process_argument_provenance() {
    let library = r#"
pub struct Wrapper<T>(std::vec::Vec<T>);
impl std::iter::FromIterator<std::string::String> for Wrapper<std::string::String> {
    fn from_iter<I: IntoIterator<Item = std::string::String>>(_: I) -> Self {
        Self(std::vec![std::string::String::from("build")])
    }
}
impl Wrapper<std::string::String> {
    pub fn first(&self) -> Option<&std::string::String> { self.0.first() }
}
"#;
    let custom = fixture(
        library,
        &mapped_main("use fixture::Wrapper as Vec;", "String"),
        &[],
        None,
    );
    let reader = step("inspect", LINUX, &["target/private/debug/tool", "inspect"]);
    let effects = custom.effects(std::slice::from_ref(&reader));
    assert!(
        mapped_writes(&effects[0]),
        "custom FromIterator replaces inspect with build"
    );
    let writer = step(
        "writer",
        LINUX,
        &["target/mapped-writer/debug/tool", "inspect"],
    );
    assert!(
        custom
            .findings(&[reader.clone(), writer], true)
            .iter()
            .any(|finding| finding.ends_with(": target/mapped-writer/debug/tool"))
    );
    let raw_local = fixture(
        library,
        &mapped_main("type r#Vec<T> = fixture::Wrapper<T>;", "String"),
        &[],
        None,
    );
    assert!(
        mapped_writes(&raw_local.effects(std::slice::from_ref(&reader))[0]),
        "raw local alias still replaces inspect with build"
    );
    assert!(
        raw_local
            .findings(
                &[
                    reader.clone(),
                    step(
                        "raw-writer",
                        LINUX,
                        &["target/mapped-writer/debug/tool", "inspect"]
                    )
                ],
                true
            )
            .iter()
            .any(|finding| finding.ends_with(": target/mapped-writer/debug/tool"))
    );
    let standard = fixture(
        library,
        &mapped_main("use std::vec::Vec;", "String"),
        &[],
        None,
    );
    assert!(!mapped_writes(&standard.effects(&[reader])[0]));
}
