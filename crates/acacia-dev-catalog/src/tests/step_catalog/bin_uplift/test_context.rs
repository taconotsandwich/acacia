use super::*;

const BUILDERS: &str = r#"
pub trait PlatformBuilder { fn prepare(&self); }
pub struct Builder;
impl PlatformBuilder for Builder {
    fn prepare(&self) {
        std::process::Command::new("target/ordinary/debug/tool").status().unwrap();
    }
}
pub fn launch() { Builder.prepare(); }
#[cfg(test)]
mod tests {
    use super::PlatformBuilder;
    struct Builder;
    impl PlatformBuilder for Builder {
        fn prepare(&self) {
            std::process::Command::new("target/test-only/debug/tool").status().unwrap();
        }
    }
    #[test]
    fn prepares_player() { Builder.prepare(); }
}
"#;

fn uses(effects: &Effects, path: &str) -> bool {
    effects.uses.keys().any(|slot| slot.to_string() == path)
}

#[test]
fn context_independent_edges_are_shared_without_sharing_test_admission() {
    let fixture = fixture(BUILDERS, "fn main() { fixture::launch(); }", &[], None);
    let program = &fixture.analysis.workspace.program;
    let launch = (
        0,
        program.crates[0]
            .unit
            .items
            .iter()
            .position(|item| item.name == "launch")
            .unwrap(),
    );
    let ordinary = program.callees(launch, &[], None, None);
    assert!(!ordinary.is_empty());
    for root in 0..program.crates.len() {
        let testing = program.callees(launch, &[], Some(root), None);
        assert_eq!(ordinary, testing);
        assert!(std::rc::Rc::ptr_eq(&ordinary, &testing));
    }
    let run = |test| program.reach([launch], &[], program.links(0), test, None, usize::MAX);
    let runtime = run(None);
    let testing = run(Some(0));
    assert!(runtime.keys().all(|&id| !program.item(id).test_only));
    assert!(testing.keys().any(|&id| program.item(id).test_only));
}

#[test]
fn runtime_and_integration_dependencies_do_not_compile_test_trait_stubs() {
    let directory = tempfile::tempdir().unwrap();
    let (production, test_only) = BUILDERS.split_once("#[cfg(test)]\nmod tests {\n").unwrap();
    let module = directory.path().join("test_builder.rs");
    std::fs::write(&module, test_only.strip_suffix("}\n").unwrap()).unwrap();
    let library = format!("{production}#[cfg(test)]\n#[path = {module:?}]\nmod tests;\n");
    let fixture = fixture(
        &library,
        "fn main() { fixture::launch(); }",
        &[("integration", "#[test] fn launch() { fixture::launch(); }")],
        None,
    );
    let steps = [
        step("runtime", LINUX, &["target/private/debug/tool"]),
        step(
            "integration",
            LINUX,
            &["cargo", "test", "-p", "fixture", "--test", "integration"],
        ),
        step(
            "unit",
            LINUX,
            &[
                "cargo",
                "test",
                "-p",
                "fixture",
                "--lib",
                "tests::prepares_player",
                "--",
                "--exact",
            ],
        ),
    ];
    let effects = fixture.effects(&steps);
    for effect in &effects[..2] {
        assert!(
            !uses(effect, "target/test-only/debug/tool"),
            "{:?}",
            effect.uses
        );
        assert!(uses(effect, "target/ordinary/debug/tool"));
    }
    assert!(uses(&effects[2], "target/test-only/debug/tool"));
    let again = fixture.effects(&steps[..1]);
    assert!(!uses(&again[0], "target/test-only/debug/tool"));
    let replace = step(
        "replace",
        LINUX,
        &["rm", "-f", "target/ordinary/debug/tool"],
    );
    assert!(
        fixture
            .findings(&[steps[0].clone(), replace], true)
            .contains(&"runtime and replace: target/ordinary/debug/tool".to_owned())
    );
}

#[test]
fn binary_test_context_and_unresolved_configuration_keep_real_dispatch() {
    let mut main = BUILDERS.replace(
        "pub fn launch() { Builder.prepare(); }",
        "fn main() { Builder.prepare(); }",
    );
    main.push_str(
        r#"
#[cfg(any(test, feature = "possible"))]
mod possible {
    use super::PlatformBuilder;
    struct Builder;
    impl PlatformBuilder for Builder {
        fn prepare(&self) {
            std::process::Command::new("target/possible/debug/tool").status().unwrap();
        }
    }
}
"#,
    );
    let fixture = fixture("", &main, &[], None);
    let steps = [
        step("runtime", LINUX, &["target/private/debug/tool"]),
        step(
            "unit",
            LINUX,
            &[
                "cargo",
                "test",
                "-p",
                "fixture",
                "--bin",
                "tool",
                "tests::prepares_player",
                "--",
                "--exact",
            ],
        ),
    ];
    let effects = fixture.effects(&steps);
    assert!(!uses(&effects[0], "target/test-only/debug/tool"));
    assert!(uses(&effects[1], "target/test-only/debug/tool"));
    for effect in &effects {
        assert!(uses(effect, "target/ordinary/debug/tool"));
        assert!(uses(effect, "target/possible/debug/tool"));
    }
    let replace = step(
        "replace",
        LINUX,
        &["rm", "-f", "target/possible/debug/tool"],
    );
    assert!(
        fixture
            .findings(&[steps[0].clone(), replace], true)
            .contains(&"runtime and replace: target/possible/debug/tool".to_owned())
    );
}

#[test]
fn selected_example_tests_use_their_own_context_without_running_main() {
    let mut fixture = fixture(
        "",
        "fn main() {}",
        &[
            (
                "shared",
                r#"#[test] fn integration() { std::process::Command::new("target/integration/debug/tool").status().unwrap(); }"#,
            ),
            (
                "shared",
                r#"
fn main() { std::process::Command::new("target/example-main/debug/tool").status().unwrap(); }
#[test] fn selected() { std::process::Command::new("target/example-test/debug/tool").status().unwrap(); }
#[test] fn filtered() { std::process::Command::new("target/filtered/debug/tool").status().unwrap(); }
"#,
            ),
        ],
        None,
    );
    fixture.analysis.workspace.program.crates[3].kind = "example".into();
    let package = fixture.inventory.packages.get_mut("fixture").unwrap();
    package.targets[3].kind = InventoryKind::Example;
    package.targets[3].target_kind = "example".into();
    let effects = fixture.effects(&[
        step(
            "example",
            LINUX,
            &[
                "cargo",
                "test",
                "-p",
                "fixture",
                "--example",
                "shared",
                "selected",
                "--",
                "--exact",
            ],
        ),
        step(
            "all",
            LINUX,
            &["cargo", "test", "-p", "fixture", "--all-targets"],
        ),
    ]);
    assert!(uses(&effects[0], "target/example-test/debug/tool"));
    for path in [
        "target/integration/debug/tool",
        "target/example-main/debug/tool",
        "target/filtered/debug/tool",
    ] {
        assert!(!uses(&effects[0], path), "{path}");
    }
    for path in [
        "target/example-test/debug/tool",
        "target/integration/debug/tool",
        "target/filtered/debug/tool",
    ] {
        assert!(uses(&effects[1], path), "{path}");
    }
    assert!(!uses(&effects[1], "target/example-main/debug/tool"));
}
