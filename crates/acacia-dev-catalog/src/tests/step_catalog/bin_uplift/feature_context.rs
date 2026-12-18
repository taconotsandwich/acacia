use super::*;

const MAIN: &str = r#"
enum Action { Run, Idle }
fn main() {
    let action = unknown();
    match action {
        #[cfg(feature = "gated")]
        Action::Run => fixture::consume(),
        _ => {}
    }
}
"#;
const LIBRARY: &str = r#"
pub fn consume() {
    std::process::Command::new("target/other/tool").status();
}
"#;
const TEST: &str = r#"
#[test]
fn runs_own_binary() {
    std::process::Command::new(env!("CARGO_BIN_EXE_tool")).status();
}
"#;

fn consumer_steps(features: bool) -> [CatalogStep; 2] {
    let mut args = vec!["cargo", "test", "-p", "fixture", "--test", "model"];
    if features {
        args.extend(["--features", "gated"]);
    }
    [
        step("read", LINUX, &args),
        step("remove", LINUX, &["rm", "-f", "target/other/tool"]),
    ]
}

#[test]
fn own_cargo_binary_keeps_only_its_proven_feature_arms() {
    let fixture = fixture(LIBRARY, MAIN, &[("model", TEST)], None);
    assert!(fixture.findings(&consumer_steps(false), true).is_empty());
    assert_eq!(
        fixture.findings(&consumer_steps(true), true),
        ["read and remove: target/other/tool"]
    );
    let direct = step("direct", LINUX, &["target/debug/tool"]);
    assert_eq!(
        fixture.findings(&[direct, consumer_steps(false)[1].clone()], true),
        ["direct and remove: target/other/tool"]
    );
}

#[test]
fn own_cargo_binary_keeps_only_its_proven_feature_blocks() {
    let main = "fn main() {\n    #[cfg(feature = \"gated\")]\n    {\n        fixture::consume();\n    }\n}\n";
    let fixture = fixture(LIBRARY, main, &[("model", TEST)], None);
    assert!(fixture.findings(&consumer_steps(false), true).is_empty());
    assert_eq!(
        fixture.findings(&consumer_steps(true), true),
        ["read and remove: target/other/tool"]
    );
}

#[test]
fn unknown_compiler_contexts_and_repeated_execution_keep_real_reads() {
    let fixture = fixture(LIBRARY, MAIN, &[("model", TEST)], None);
    for first_unknown in [false, true] {
        let mut steps = consumer_steps(false);
        if first_unknown {
            steps[0].lines.insert(0, vec!["target/debug/tool".to_owned()]);
        } else {
            steps[0].lines.push(vec!["target/debug/tool".to_owned()]);
        }
        assert_eq!(fixture.findings(&steps, true), ["read and remove: target/other/tool"]);
    }
    let mut configured = consumer_steps(false);
    configured[0].env.insert(
        "RUSTFLAGS".to_owned(),
        crate::step_catalog::EnvValue::Literal("--cfg feature=\"gated\"".to_owned()),
    );
    assert_eq!(
        fixture.findings(&configured, true),
        ["read and remove: target/other/tool"]
    );
    for variable in ["CARGO_HOME", "HOME", "USERPROFILE", "RUSTUP_HOME"] {
        let mut alternate = consumer_steps(false);
        alternate[0].env.insert(
            variable.to_owned(),
            crate::step_catalog::EnvValue::Literal("alternate-config".to_owned()),
        );
        assert_eq!(
            fixture.findings(&alternate, true),
            ["read and remove: target/other/tool"],
            "{variable}"
        );
    }
    let linker = r#"fn main() {
        println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
            println!("cargo:rustc-link-arg-bin=tool=-Wl,--export-dynamic");
        }
    }"#;
    let neutral = super::fixture(LIBRARY, MAIN, &[("model", TEST)], Some(linker));
    assert!(neutral.findings(&consumer_steps(false), true).is_empty());
    let link_search = r#"fn main() {
        println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
        println!("cargo:rerun-if-env-changed=LD_LIBRARY_PATH");
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
            if let Some(paths) = std::env::var_os("LD_LIBRARY_PATH") {
                for dir in std::env::split_paths(&paths) {
                    if dir.is_absolute()
                        && dir
                            .parent()
                            .is_some_and(|prefix| prefix.join("share/licenses").is_dir())
                    {
                        println!("cargo:rustc-link-search=native={}", dir.display());
                    }
                }
            }
            println!("cargo:rustc-link-arg-bin=tool=-Wl,-rpath,$ORIGIN/../lib");
        }
    }"#;
    let neutral_link_search = super::fixture(LIBRARY, MAIN, &[("model", TEST)], Some(link_search));
    assert!(neutral_link_search.findings(&consumer_steps(false), true).is_empty());
    for script in [
        r#"fn main() { println!("cargo:rustc-cfg=feature=\"gated\""); }"#,
        r#"fn emit() { println!("cargo:rustc-cfg=feature=\"gated\""); } fn main() { emit(); }"#,
        r#"fn main() { println!("cargo:rustc-link-arg-bin=tool=x\ncargo:rustc-cfg=feature=\"gated\""); }"#,
        r#"fn main() { println!("cargo:rustc-link-search=native={}", "x\ncargo:rustc-cfg=feature=\"gated\""); }"#,
        r#"fn main() {
            if std::env::var_os("CARGO_FEATURE_GATED").is_some() {
                println!("cargo:rustc-link-arg-bin=tool=-Wl,--export-dynamic");
            }
        }"#,
        r#"fn main() {
            if std::env::var("CARGO_CFG_FEATURE").as_deref() == Ok("gated") {
                println!("cargo:rustc-link-arg-bin=tool=-Wl,--export-dynamic");
            }
        }"#,
        r#"macro_rules! println { ($($args:tt)*) => { std::println!("cargo:rustc-cfg=feature=\"gated\"") }; }
        fn main() { println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS"); }"#,
    ] {
        let custom = super::fixture(LIBRARY, MAIN, &[("model", TEST)], Some(script));
        assert_eq!(
            custom.findings(&consumer_steps(false), true),
            ["read and remove: target/other/tool"],
            "{script}"
        );
    }
}

#[test]
fn canonical_cli_without_editor_does_not_execute_editor_child() {
    let catalog = live_catalog_steps();
    let writer = catalog
        .iter()
        .find(|step| step.id == "breadth.acacia-play-child")
        .unwrap();
    for parent in [
        "breadth.acacia-cli",
        "fast.cli-command-output",
        "fast.test-framework-cli-process",
    ] {
        let live = Live::load();
        let reader = catalog.iter().find(|step| step.id == parent).unwrap();
        let (effects, errors) = live.effects(&[reader.clone(), writer.clone()]);
        assert!(errors.is_empty(), "{errors:?}");
        let actual = findings(&[reader.clone(), writer.clone()], &effects, true);
        assert!(actual.is_empty(), "{parent}: {actual:?}");
        let direct = step(
            "direct",
            Some(writer.host.as_str()),
            &["target/debug/acacia-play-child"],
        );
        let (effects, errors) = live.effects(&[direct.clone(), writer.clone()]);
        assert!(errors.is_empty());
        assert!(
            findings(&[direct, writer.clone()], &effects, true)
                .iter()
                .any(|finding| finding.ends_with("target/debug/acacia-play-child"))
        );
    }
}

#[test]
fn a_disabled_or_unknown_literal_arm_keeps_the_actual_fallback() {
    let main = r#"
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let action = args.first().cloned().unwrap_or_default();
    match action.as_str() {
        #[cfg(feature = "gated")] "inspect" => {},
        _ => fixture::consume(),
    }
}
"#;
    for main in [
        main.to_owned(),
        main.replace("feature = \"gated\"", "target_os = \"other\""),
        main.replace("feature = \"gated\"", "all(feature = \"gated\", target_os = \"other\")"),
    ] {
        let fixture = fixture(LIBRARY, &main, &[], None);
        let read = step("read", LINUX, &["cargo", "run", "-p", "fixture", "--", "inspect"]);
        let remove = consumer_steps(false)[1].clone();
        assert_eq!(
            fixture.findings(&[read.clone(), remove.clone()], true),
            ["read and remove: target/other/tool"]
        );
        let mut unknown = read;
        unknown.env.insert(
            "CARGO_HOME".to_owned(),
            crate::step_catalog::EnvValue::Literal("alternate-config".to_owned()),
        );
        assert_eq!(
            fixture.findings(&[unknown, remove], true),
            ["read and remove: target/other/tool"]
        );
    }
}

fn with_bridge(fixture: Fixture, backedge: bool) -> Fixture {
    let Fixture {
        analysis,
        mut inventory,
    } = fixture;
    let mut crates = analysis.workspace.program.crates;
    let mut members = analysis.workspace.members;
    let bridge = crates.len();
    // A dev dependency of A may enable A/gated through its normal dependency.
    if backedge {
        crates[0].deps.insert("bridge".to_owned(), bridge);
    }
    crates.push(Crate {
        package: "bridge".to_owned(),
        target: "bridge".to_owned(),
        kind: "lib".to_owned(),
        unit: unit_of("").unwrap().into(),
        deps: if backedge {
            BTreeMap::from([("renamed_fixture".to_owned(), 0)])
        } else {
            BTreeMap::new()
        },
        normal: if backedge { BTreeSet::from([0]) } else { BTreeSet::new() },
        external_dependencies: BTreeMap::new(),
    });
    members.insert(
        "bridge".to_owned(),
        Member {
            manifest: "bridge/Cargo.toml".to_owned(),
            ..Member::default()
        },
    );
    let target = fixture_target("bridge", "lib", InventoryKind::Library);
    inventory.packages.insert(
        "bridge".to_owned(),
        fixture_inventory(vec![target]).packages.remove("fixture").unwrap(),
    );
    Fixture {
        analysis: Analysis::new(Workspace::new(crates, members, &[]).unwrap()),
        inventory,
    }
}

#[test]
fn dependency_backedges_cannot_prove_an_absent_root_feature() {
    let fixture = with_bridge(fixture(LIBRARY, MAIN, &[("model", TEST)], None), true);
    assert_eq!(
        fixture.findings(&consumer_steps(false), true),
        ["read and remove: target/other/tool"]
    );
    assert_eq!(
        fixture.findings(&consumer_steps(true), true),
        ["read and remove: target/other/tool"]
    );
}

#[test]
fn a_multiple_root_command_does_not_invent_singleton_compiler_proof() {
    let fixture = with_bridge(fixture(LIBRARY, MAIN, &[("model", TEST)], None), false);
    let read = step(
        "read",
        LINUX,
        &["cargo", "test", "-p", "fixture", "-p", "bridge", "--test", "model"],
    );
    let effects = fixture.reader().step(&read);
    assert!(
        effects
            .errors
            .iter()
            .any(|error| error.contains("requires one exact package")),
        "{:?}",
        effects.errors
    );
    assert!(
        fixture
            .findings(&consumer_steps(true), true)
            .iter()
            .any(|finding| finding.ends_with("target/other/tool"))
    );
}

#[test]
fn inactive_optional_links_keep_enabled_unknown_and_alternate_paths() {
    fn linked(always: bool, script: Option<&str>) -> Fixture {
        let library = "pub struct Task; impl Task { pub fn go(&self) {} }";
        let main = if always {
            "fn main() { always::consume(); }"
        } else {
            r#"fn main() {
            fixture::Task.go();
            match unknown() {
                #[cfg(feature = "gated")]
                true => optional::consume(),
                _ => {}
            }
        }"#
        };
        let mut fixture = fixture(library, main, &[("model", TEST)], script);
        let mut crates = std::mem::take(&mut fixture.analysis.workspace.program.crates);
        let extra = super::super::program::Crate {
            package: "optional".to_owned(),
            target: "optional".to_owned(),
            kind: "lib".to_owned(),
            deps: BTreeMap::new(),
            normal: BTreeSet::new(),
            external_dependencies: BTreeMap::new(),
            unit: super::super::source::unit_of(
                r#"
            pub struct Task;
            impl Task { pub fn go(&self) { consume(); } }
            pub fn consume() { std::process::Command::new("target/other/tool").status(); }
        "#,
            )
            .unwrap()
            .into(),
        };
        let other = crates.len();
        crates.push(extra);
        for compiled in &mut crates[..other] {
            compiled.deps.insert("optional".to_owned(), other);
            compiled.normal.insert(other);
            if always {
                compiled.deps.insert("always".to_owned(), other);
            }
        }
        fixture.analysis.workspace.program = super::super::program::Program::new(crates);
        fixture.analysis.workspace.program.optional_dependencies.insert(
            ("fixture".to_owned(), "optional".to_owned()),
            BTreeSet::from(["gated".to_owned()]),
        );
        fixture
    }
    let fixture = linked(false, None);
    assert!(fixture.findings(&consumer_steps(false), true).is_empty());
    assert_eq!(
        fixture.findings(&consumer_steps(true), true),
        ["read and remove: target/other/tool"]
    );
    let mut unknown = consumer_steps(false);
    unknown[0].env.insert(
        "CARGO_HOME".to_owned(),
        crate::step_catalog::EnvValue::Literal("other".to_owned()),
    );
    assert_eq!(fixture.findings(&unknown, true), ["read and remove: target/other/tool"]);
    assert_eq!(
        linked(true, None).findings(&consumer_steps(false), true),
        ["read and remove: target/other/tool"]
    );
    // A build script may print a `feature` cfg, but only Cargo's features
    // link an optional dependency.
    let scripted = linked(
        false,
        Some(r#"fn main() { println!("cargo:rustc-link-search=native={}", "x\ncargo:rustc-cfg=feature=\"gated\""); }"#),
    );
    assert!(scripted.findings(&consumer_steps(false), true).is_empty());
    assert_eq!(
        scripted.findings(&consumer_steps(true), true),
        ["read and remove: target/other/tool"]
    );
}
