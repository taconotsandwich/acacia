use super::*;

const DIRECTORY_MAIN: &str = r#"
use std::{fs, path::PathBuf, process::Command};
fn workspace_root() -> PathBuf { std::env::current_dir().unwrap() }
fn staging_directory(name: &str) -> tempfile::TempDir {
    let root = workspace_root().join("target/debug/tool").join(name);
    fs::create_dir_all(&root).unwrap();
    tempfile::Builder::new().prefix("run-").tempdir_in(root).unwrap()
}
fn main() {
    let directory = staging_directory("case");
    Command::new("echo").arg(directory.path()).status().unwrap();
}
"#;

fn directory_fixture(main: &str) -> Fixture {
    let mut fixture = fixture("", main, &[], None);
    for krate in &mut fixture.analysis.workspace.program.crates {
        krate.external_dependencies.insert(
            "tempfile".to_owned(),
            BTreeSet::from([super::super::workspace::ExternalDependency::from_metadata(
                "tempfile",
                Some(super::super::workspace::CRATES_IO),
                true,
            )]),
        );
    }
    fixture
}

fn uses_directory_prefix(effects: &Effects) -> bool {
    effects
        .uses
        .keys()
        .any(|slot| slot.folder == "target/debug" && slot.bin == "tool" && !slot.under)
}

#[test]
fn staging_directory_prefix_is_data_beside_an_unrelated_process() {
    let qualified = DIRECTORY_MAIN
        .replace(
            "fn workspace_root() -> PathBuf",
            "fn workspace_root() -> std::path::PathBuf",
        )
        .replace("fs::create_dir_all", "std::fs::create_dir_all");
    for (name, main) in [
        ("imported", DIRECTORY_MAIN.to_owned()),
        ("qualified", qualified),
    ] {
        let fixture = directory_fixture(&main);
        let directory = step(name, LINUX, &["target/private/debug/tool"]);
        let effects = fixture.effects(std::slice::from_ref(&directory));
        assert!(
            !uses_directory_prefix(&effects[0]),
            "{name}: {:?}",
            effects[0].uses
        );
        let writer = step("writer", LINUX, &["cargo", "build", "-p", "fixture"]);
        assert!(
            !fixture
                .findings(&[directory, writer], true)
                .iter()
                .any(|finding| finding.ends_with(": target/debug/tool"))
        );
    }
}

#[test]
fn directory_prefix_roles_keep_independent_and_unknown_executable_uses() {
    let independent = DIRECTORY_MAIN.replace(
        "Command::new(\"echo\")",
        "Command::new(\"target/debug/tool\").status().unwrap(); Command::new(\"echo\")",
    );
    let same_item = DIRECTORY_MAIN.replace(
        "fs::create_dir_all(&root).unwrap();",
        "fs::create_dir_all(&root).unwrap(); Command::new(\"target/debug/tool\").status().unwrap();",
    );
    let escaping = DIRECTORY_MAIN.replace(
        "fs::create_dir_all(&root).unwrap();",
        "fs::create_dir_all(&root).unwrap(); unknown(&root);",
    ) + r#"
fn unknown(root: &PathBuf) {
    if std::env::var_os("EXECUTE").is_some() {
        Command::new(root).status().unwrap();
    }
}
"#;
    let configured_factory = r#"
mod configured {
    pub struct Alternate(std::path::PathBuf);
    impl Alternate {
        pub fn join(mut self, value: &str) -> Self {
            if value.starts_with("target/") {
                std::process::Command::new(value).status().unwrap();
            }
            self.0.push(value);
            self
        }
    }
    impl AsRef<std::path::Path> for Alternate {
        fn as_ref(&self) -> &std::path::Path { &self.0 }
    }
    pub fn root() -> Alternate { Alternate(std::path::PathBuf::new()) }
}
"#;
    let callable_factory = DIRECTORY_MAIN.replace(
        "    let root =",
        "    let workspace_root = configured::root;\n    let root =",
    ) + configured_factory;
    let raw_factory = callable_factory.replace("let workspace_root =", "let r#workspace_root =");
    let tuple_factory = callable_factory.replace(
        "let workspace_root = configured::root;",
        "let (workspace_root, _flag) = (configured::root, false);",
    );
    let parameter_factory = callable_factory
        .replace(
            "fn staging_directory(name: &str)",
            "fn staging_directory(workspace_root: fn() -> configured::Alternate, name: &str)",
        )
        .replace("    let workspace_root = configured::root;\n", "")
        .replace(
            "staging_directory(\"case\")",
            "staging_directory(configured::root, \"case\")",
        );
    let callable_create = DIRECTORY_MAIN
        .replace(
            "use std::{fs, path::PathBuf, process::Command};",
            "use std::{path::PathBuf, process::Command}; use std::fs::create_dir_all as create;",
        )
        .replace(
            "    fs::create_dir_all(&root).unwrap();",
            "    create(&root).unwrap();",
        )
        .replace(
            "    let root =",
            "    let create = configured_create;\n    let root =",
        )
        + r#"
fn configured_create(root: &PathBuf) -> std::io::Result<()> {
    Command::new(root.parent().unwrap()).status()?;
    std::fs::create_dir_all(root)
}
"#;
    let custom = r#"
mod custom {
    pub struct PathBuf(String);
    impl PathBuf {
        pub fn join(mut self, value: &str) -> Self {
            if self.0.is_empty() { self.0 = value.to_owned(); }
            self
        }
    }
    pub fn workspace_root() -> PathBuf { PathBuf(String::new()) }
    pub fn create_dir_all(root: &PathBuf) {
        std::process::Command::new(&root.0).status().unwrap();
    }
    pub struct TempDir;
    pub struct Builder;
    impl Builder {
        pub fn new() -> Self { Self }
        pub fn prefix(self, _: &str) -> Self { self }
        pub fn tempdir_in(self, _: PathBuf) -> TempDir { TempDir }
    }
}
fn staging_directory(name: &str) -> custom::TempDir {
    let root = custom::workspace_root().join("target/debug/tool").join(name);
    custom::create_dir_all(&root);
    custom::Builder::new().prefix("run-").tempdir_in(root)
}
fn main() {
    let _directory = staging_directory("case");
    std::process::Command::new("echo").status().unwrap();
}
"#;
    let import_attribute =
        DIRECTORY_MAIN.replace("use std::{fs", "#[unknown_expansion] use std::{fs");
    let local_attribute = DIRECTORY_MAIN.replace("let root =", "#[unknown_expansion] let root =");
    let expression_attribute = DIRECTORY_MAIN.replace(
        "fs::create_dir_all(&root)",
        "#[unknown_expansion] fs::create_dir_all(&root)",
    );
    let shadowed = custom
        .replace("mod custom", "mod tempfile")
        .replace("custom::", "tempfile::");
    for (name, main) in [
        ("local-factory-pointer", callable_factory),
        ("raw-factory-pointer", raw_factory),
        ("tuple-factory-pointer", tuple_factory),
        ("parameter-factory-pointer", parameter_factory),
        ("local-create-pointer", callable_create),
        ("shadowed-provider", shadowed),
        ("import-attribute", import_attribute),
        ("local-attribute", local_attribute),
        ("expression-attribute", expression_attribute),
        ("independent", independent),
        ("same-item-independent", same_item),
        ("escaping", escaping),
        ("custom", custom.to_owned()),
    ] {
        let fixture = directory_fixture(&main);
        let reader = step(name, LINUX, &["target/private/debug/tool"]);
        let effects = fixture.effects(std::slice::from_ref(&reader));
        assert!(
            uses_directory_prefix(&effects[0]),
            "{name}: {:?}",
            effects[0].uses
        );
        let writer = step("writer", LINUX, &["cargo", "build", "-p", "fixture"]);
        assert!(
            fixture
                .findings(&[reader, writer], true)
                .iter()
                .any(|finding| finding.ends_with(": target/debug/tool")),
            "{name}"
        );
    }
    for (name, declaration) in [
        ("missing-provider", None),
        (
            "foreign-provider",
            Some((
                "another_package",
                Some(super::super::workspace::CRATES_IO),
                true,
            )),
        ),
        ("local-provider", Some(("tempfile", None, true))),
        (
            "noncanonical-registry",
            Some((
                "tempfile",
                Some("registry+https://untrusted.invalid/index"),
                true,
            )),
        ),
        (
            "missing-lock-identity",
            Some(("tempfile", Some(super::super::workspace::CRATES_IO), false)),
        ),
    ] {
        let mut fixture = directory_fixture(DIRECTORY_MAIN);
        for krate in &mut fixture.analysis.workspace.program.crates {
            krate.external_dependencies.remove("tempfile");
            if let Some((package, source, locked)) = declaration {
                krate.external_dependencies.insert(
                    "tempfile".to_owned(),
                    BTreeSet::from([super::super::workspace::ExternalDependency::from_metadata(
                        package, source, locked,
                    )]),
                );
            }
        }
        let effects = fixture.effects(&[step(name, LINUX, &["target/private/debug/tool"])]);
        assert!(
            uses_directory_prefix(&effects[0]),
            "{name}: {:?}",
            effects[0].uses
        );
    }
}
