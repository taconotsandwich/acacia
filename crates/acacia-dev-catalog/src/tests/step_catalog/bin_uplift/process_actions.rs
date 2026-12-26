use super::*;

const INSPECTOR: &str = r#"
use std::process::{Command, Stdio};
pub fn inspect(root: &std::path::Path) {
    let mut command = Command::new("just");
    command.arg("--justfile").arg(root.join("justfile"))
        .args(["--dump", "--dump-format", "json"]);
    let _result = capture(&mut command);
    let _text = format!("{_result:?}");
}
fn capture(command: &mut Command) -> std::io::Result<std::process::Output> {
    Sink::prepare(command);
    let result = command.output();
    result
}
struct Sink;
impl Sink {
    fn prepare(command: &mut Command) { command.stdin(Stdio::null()); }
}
"#;

fn inspection_steps() -> [CatalogStep; 2] {
    [
        step("read", LINUX, &["cargo", "test", "-p", "fixture", "--test", "model"]),
        step(
            "writer",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
    ]
}

#[test]
fn readonly_source_inspection_does_not_execute_nearby_model_data() {
    for library in [
        INSPECTOR.to_owned(),
        INSPECTOR.replace("format!", "std::format!"),
        INSPECTOR.replace(
            "Sink::prepare(command);",
            "#[cfg(unix)] Sink::prepare(command); #[cfg(windows)] Sink::prepare(command); let _ = command;",
        ),
        INSPECTOR.replace("Sink::prepare(command);", "command.creation_flags(4);")
            + "use std::os::windows::process::CommandExt;",
        INSPECTOR.replace("Sink::prepare(command);", "command.creation_flags(4);")
            + "use std::os::windows::process::CommandExt as _;",
    ] {
        let fixture = fixture(
            &library,
            "fn main() {}",
            &[(
                "model",
                r#"
#[test]
fn model_data() {
    let expected = "target/debug/tool";
    fixture::inspect(std::path::Path::new("."));
    assert!(expected.ends_with("tool"));
}
"#,
            )],
            None,
        );
        let steps = inspection_steps();
        let actual = fixture.findings(&steps, true);
        assert!(actual.is_empty(), "{actual:?}");
        // A real direct executable consumer still collides with the same writer.
        let direct = step("direct", LINUX, &["target/debug/tool"]);
        assert_eq!(
            fixture.findings(&[direct, steps[1].clone()], true),
            ["direct and writer: target/debug/tool"]
        );
    }
}

#[test]
fn unknown_or_mutated_inspection_commands_keep_real_target_conflicts() {
    let variants = [
        // Extra recipe arguments are not a proven read-only action.
        INSPECTOR.replace("\"--dump-format\", \"json\"", "\"--dump-format\", \"json\", \"run\""),
        // A forwarded mutable command may not be given new arguments.
        INSPECTOR.replace("Sink::prepare(command);", "command.arg(\"run\");"),
        // A helper returning an I/O setter result leaks a mutable alias.
        INSPECTOR.replace(
            "Sink::prepare(command);",
            "let alias = leak(command); alias.arg(\"run\");",
        ) + r#"
fn leak(command: &mut Command) -> &mut Command { command.stdin(Stdio::null()) }
"#,
        // An opaque expansion need not spell the command identifier.
        INSPECTOR.replace("Sink::prepare(command);", "opaque::replace!();"),
        // The std formatter cannot hide an opaque nested expansion.
        INSPECTOR.replace("format!(\"{_result:?}\")", "format!(\"{:?}\", opaque::replace!())"),
        // An imported formatter spelling is not a standard macro proof.
        INSPECTOR.replace(
            "use std::process::{Command, Stdio};",
            "use opaque::format; use std::process::{Command, Stdio};",
        ),
        // An unresolved consumer can replace or mutate the command.
        INSPECTOR.replace("Sink::prepare(command);", "unknown(command);"),
        INSPECTOR.replace("Sink::prepare(command);", "command.creation_flags(4);") + "use opaque::CommandExt;",
        INSPECTOR.replace("Sink::prepare(command);", "command.creation_flags(4);") + "use opaque::CommandExt as _;",
        INSPECTOR.replace("Sink::prepare(command);", "#[opaque] command.stdin(Stdio::null());"),
        // Replacing it with a target process remains a real read.
        INSPECTOR.replace(
            "Sink::prepare(command);",
            "*command = Command::new(\"target/debug/tool\");",
        ),
        // An independent real launch is not hidden by an inspector.
        INSPECTOR.replace(
            "let _result = capture(&mut command);",
            "let _result = capture(&mut command); Command::new(\"target/debug/tool\").status();",
        ),
        // A macro that receives the command is an unknown mutation boundary.
        INSPECTOR.replace("Sink::prepare(command);", "unknown!(command);"),
        // The same spelling on a custom API cannot establish a Just action.
        INSPECTOR.replace(
            "use std::process::{Command, Stdio};",
            r#"
use std::process::Stdio;
struct Command;
impl Command {
    fn new(_: &str) -> Self { Self }
    fn arg<T>(&mut self, _: T) -> &mut Self { self }
    fn args<T>(&mut self, _: T) -> &mut Self { self }
    fn stdin<T>(&mut self, _: T) -> &mut Self { self }
    fn output(&mut self) -> std::io::Result<std::process::Output> { unknown() }
}
"#,
        ),
        // Unknown expression attributes cannot establish the program/argv.
        INSPECTOR.replace("Command::new(\"just\")", "Command::new(#[unknown] \"just\")"),
        INSPECTOR.replace(".args([", ".args(#[unknown] ["),
        // Unknown dynamic path callbacks do not establish a readonly builder.
        INSPECTOR.replace("root.join(\"justfile\")", "unknown_path()"),
        // A shadowed path parameter cannot prove the receiver's standard type.
        INSPECTOR.replace(
            "let mut command = Command::new(\"just\");",
            "let root = unknown_path(); let mut command = Command::new(\"just\");",
        ),
        // Conditional builder arguments do not prove an action ran.
        INSPECTOR
            .replace(
                "command.arg(\"--justfile\")",
                "if unknown() { command.arg(\"--justfile\")",
            )
            .replace(
                ".args([\"--dump\", \"--dump-format\", \"json\"]);",
                ".args([\"--dump\", \"--dump-format\", \"json\"]); }",
            ),
    ];
    for library in variants {
        let fixture = fixture(
            &library,
            "fn main() {}",
            &[(
                "model",
                r#"
#[test]
fn model_data() { fixture::inspect(std::path::Path::new(".")); assert!("target/debug/tool".ends_with("tool")); }
"#,
            )],
            None,
        );
        assert_eq!(
            fixture.findings(&inspection_steps(), true),
            ["read and writer: target/debug/tool"],
            "{library}"
        );
    }
}

fn scoped_inspection(library: &str) -> Fixture {
    fixture(
        library,
        "fn main() {}",
        &[(
            "model",
            r#"
#[test]
fn model_data() {
    let expected = "target/debug/tool";
    fixture::inspector::inspect(std::path::Path::new("."));
    assert!(expected.ends_with("tool"));
}
"#,
        )],
        None,
    )
}

#[test]
fn local_standard_imports_are_not_shadowed_by_sibling_or_outer_types() {
    for declarations in [
        "mod unrelated { pub struct Command; pub struct Path; pub trait CommandExt {} }",
        "struct Command; struct Path; trait CommandExt {}",
    ] {
        let fixture = scoped_inspection(&format!("{declarations}\npub mod inspector {{ {INSPECTOR} }}"));
        let steps = inspection_steps();
        let actual = fixture.findings(&steps, true);
        assert!(actual.is_empty(), "{declarations}: {actual:?}");
        let direct = step("direct", LINUX, &["target/debug/tool"]);
        assert_eq!(
            fixture.findings(&[direct, steps[1].clone()], true),
            ["direct and writer: target/debug/tool"]
        );
    }
}

#[test]
fn same_scope_declarations_and_unproven_parent_imports_keep_conflicts() {
    let mut variants = [
        "struct Command;",
        "enum Command {}",
        "union Command { value: u8 }",
        "type r#Command = opaque::Command;",
        "trait Command {}",
        "trait Command = opaque::Trait;",
        "extern crate Command;",
        "extern crate opaque as Command;",
        "mod Command {}",
        "mod std {}",
    ]
    .into_iter()
    .map(|declaration| format!("pub mod inspector {{ #[cfg(feature = \"custom\")] {declaration} {INSPECTOR} }}"))
    .collect::<Vec<_>>();
    // A child cannot inherit its parent's imports as its own API provenance.
    variants.push(format!(
        "use std::process::{{Command, Stdio}}; pub mod inspector {{ {} }}",
        INSPECTOR.replace("use std::process::{Command, Stdio};", "")
    ));
    // Existing glob and opaque import boundaries remain conservative too.
    variants.push(format!("use unknown::*; pub mod inspector {{ {INSPECTOR} }}"));
    variants.push(format!(
        "pub mod inspector {{ #[opaque] use unknown::Other; {INSPECTOR} }}"
    ));
    for library in variants {
        let fixture = scoped_inspection(&library);
        assert_eq!(
            fixture.findings(&inspection_steps(), true),
            ["read and writer: target/debug/tool"],
            "{library}"
        );
    }
}

#[test]
fn actual_catalog_inspector_preserves_commands_across_its_real_module_tree() {
    use super::super::program::Program;
    use super::super::source::unit;

    let root = acacia_dev_support::workspace_root().unwrap();
    let compiled = unit(&root.join("crates/acacia-dev-catalog/src/lib.rs")).unwrap();
    let support = unit(&root.join("crates/acacia-dev-support/src/lib.rs")).unwrap();
    let supervisor = unit(&root.join("crates/acacia-process-supervisor/src/lib.rs")).unwrap();
    // Retain the real model type: it participates in dynamic reachability,
    // while its unrelated module must not shadow the inspector's std import.
    assert!(compiled.types.contains_key("Command"));
    let program = Program::new(vec![
        Crate {
            package: "acacia-dev-catalog".to_owned(),
            target: "acacia_dev_catalog".to_owned(),
            kind: "lib".to_owned(),
            unit: compiled.into(),
            external_dependencies: BTreeMap::new(),
            deps: BTreeMap::from([("acacia_dev_support".to_owned(), 1)]),
            normal: BTreeSet::from([1]),
        },
        Crate {
            package: "acacia-dev-support".to_owned(),
            target: "acacia_dev_support".to_owned(),
            kind: "lib".to_owned(),
            unit: support.into(),
            external_dependencies: BTreeMap::new(),
            deps: BTreeMap::from([("acacia_process_supervisor".to_owned(), 2)]),
            normal: BTreeSet::from([2]),
        },
        Crate {
            package: "acacia-process-supervisor".to_owned(),
            target: "acacia_process_supervisor".to_owned(),
            kind: "lib".to_owned(),
            unit: supervisor.into(),
            external_dependencies: BTreeMap::new(),
            deps: BTreeMap::new(),
            normal: BTreeSet::new(),
        },
    ]);
    let inspectors = program
        .ids()
        .filter(|id| {
            let item = program.item(*id);
            item.module == ["step_catalog", "dump"] && item.name == "read"
        })
        .collect::<Vec<_>>();
    assert_eq!(inspectors.len(), 1);
    for test in [None, Some(0)] {
        assert!(program.only_inspects(inspectors[0], test), "{test:?}");
    }

    let ps_readers = program
        .ids()
        .filter(|id| {
            let item = program.item(*id);
            item.module == ["unix"] && item.name == "read_ps_process_table"
        })
        .collect::<Vec<_>>();
    assert_eq!(ps_readers.len(), 1);
    for test in [None, Some(0)] {
        assert!(program.only_inspects(ps_readers[0], test), "{test:?}");
    }
}

const PS_INSPECTOR: &str = r#"
use std::process::{Command, Stdio};
pub fn inspect() {
    let mut command = Command::new("/bin/ps");
    command.args(["-Aww", "-o", "pid=,ppid=,pgid=,state=,command="]);
    command.stdin(Stdio::null());
    let _result = command.output();
}
"#;

fn ps_model_fixture(library: &str) -> Fixture {
    fixture(
        library,
        "fn main() {}",
        &[(
            "model",
            r#"
#[test]
fn model_data() {
    let expected = "target/debug/tool";
    fixture::inspect();
    assert!(expected.ends_with("tool"));
}
"#,
        )],
        None,
    )
}

#[test]
fn readonly_ps_inspection_does_not_execute_nearby_model_data() {
    for library in [
        PS_INSPECTOR.to_owned(),
        PS_INSPECTOR.replace(
            "command.stdin(Stdio::null());\n    let _result = command.output();",
            "let _result = command.stdin(Stdio::null()).output();",
        ),
        PS_INSPECTOR.replace(
            "command.args([\"-Aww\", \"-o\", \"pid=,ppid=,pgid=,state=,command=\"]);",
            "command.arg(\"-Aww\").arg(\"-o\").arg(\"pid=,state=\");",
        ),
    ] {
        let fixture = ps_model_fixture(&library);
        let steps = inspection_steps();
        let actual = fixture.findings(&steps, true);
        assert!(actual.is_empty(), "{library}\n{actual:?}");
        let direct = step("direct", LINUX, &["target/debug/tool"]);
        assert_eq!(
            fixture.findings(&[direct, steps[1].clone()], true),
            ["direct and writer: target/debug/tool"]
        );
    }
}

#[test]
fn ps_inspection_with_variable_program_keeps_real_target_conflicts() {
    let library = PS_INSPECTOR.replace(
        "let mut command = Command::new(\"/bin/ps\");",
        "let program = \"/bin/ps\";\n    let mut command = Command::new(program);",
    );
    let fixture = ps_model_fixture(&library);
    assert_eq!(
        fixture.findings(&inspection_steps(), true),
        ["read and writer: target/debug/tool"]
    );
}

#[test]
fn ps_inspection_with_variable_argument_keeps_real_target_conflicts() {
    for library in [
        PS_INSPECTOR.replace(
            "command.args([\"-Aww\", \"-o\", \"pid=,ppid=,pgid=,state=,command=\"]);",
            "let cols = \"pid=\";\n    command.args([\"-Aww\", \"-o\", cols]);",
        ),
        PS_INSPECTOR.replace(
            "command.args([\"-Aww\", \"-o\", \"pid=,ppid=,pgid=,state=,command=\"]);",
            "let cols = \"pid=\";\n    command.arg(\"-Aww\").arg(\"-o\").arg(cols);",
        ),
    ] {
        let fixture = ps_model_fixture(&library);
        assert_eq!(
            fixture.findings(&inspection_steps(), true),
            ["read and writer: target/debug/tool"],
            "{library}"
        );
    }
}

#[test]
fn ps_inspection_with_other_ps_program_keeps_real_target_conflicts() {
    for program in ["ps", "/usr/bin/ps", "/usr/local/bin/ps"] {
        let library = PS_INSPECTOR.replace("\"/bin/ps\"", &format!("\"{program}\""));
        let fixture = ps_model_fixture(&library);
        assert_eq!(
            fixture.findings(&inspection_steps(), true),
            ["read and writer: target/debug/tool"],
            "{program}"
        );
    }
}

#[test]
fn ps_inspection_via_shell_keeps_real_target_conflicts() {
    for shell in ["sh", "/bin/sh"] {
        let library = format!(
            r#"
use std::process::{{Command, Stdio}};
pub fn inspect() {{
    let mut command = Command::new("{shell}");
    command.args(["-c", "/bin/ps -Aww -o pid=,ppid=,pgid=,state=,command="]);
    command.stdin(Stdio::null());
    let _result = command.output();
}}
"#
        );
        let fixture = ps_model_fixture(&library);
        assert_eq!(
            fixture.findings(&inspection_steps(), true),
            ["read and writer: target/debug/tool"],
            "{shell}"
        );
    }
}

#[test]
fn ps_inspection_with_mutated_or_unknown_args_or_leaked_command_keeps_conflicts() {
    let variants = [
        PS_INSPECTOR.replace("pid=,ppid=,pgid=,state=,command=", "pid=,unknown="),
        PS_INSPECTOR.replace("pid=,ppid=,pgid=,state=,command=", ""),
        PS_INSPECTOR.replace("pid=,ppid=,pgid=,state=,command=", "pid=,"),
        PS_INSPECTOR.replace(
            "\"-Aww\", \"-o\", \"pid=,ppid=,pgid=,state=,command=\"",
            "\"-Aww\", \"-o\", \"pid=\", \"extra\"",
        ),
        PS_INSPECTOR.replace("\"-Aww\", \"-o\", \"pid=,ppid=,pgid=,state=,command=\"", "\"-ef\""),
        PS_INSPECTOR.replace(
            "command.stdin(Stdio::null());",
            "command.stdin(Stdio::null());\n    command.arg(\"-ef\");",
        ),
        PS_INSPECTOR.replace(
            "command.stdin(Stdio::null());",
            "let alias = command.stdin(Stdio::null());\n    alias.arg(\"-ef\");",
        ),
        PS_INSPECTOR.replace(
            "command.stdin(Stdio::null());",
            "command = Command::new(\"target/debug/tool\");",
        ),
        PS_INSPECTOR.replace("command.stdin(Stdio::null());", "unknown!(command);"),
    ];
    for library in variants {
        let fixture = ps_model_fixture(&library);
        assert_eq!(
            fixture.findings(&inspection_steps(), true),
            ["read and writer: target/debug/tool"],
            "{library}"
        );
    }
}
