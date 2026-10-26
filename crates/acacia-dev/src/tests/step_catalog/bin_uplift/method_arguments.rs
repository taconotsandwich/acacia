use super::*;

const METHODS: &str = r#"
pub struct Quiet;
pub struct Loud;
impl Quiet { pub fn command(&self) {} }
impl Loud {
    pub fn command(&self, job: usize) {
        let _ = job;
        std::process::Command::new("target/debug/tool").status();
    }
}
pub fn inspect() { let quiet = Quiet; let _other = Loud; quiet.command(); }
"#;

fn method_findings(library: &str) -> Vec<String> {
    let fixture = fixture(
        library,
        "fn main() {}",
        &[("model", "#[test] fn model() { fixture::inspect(); }")],
        None,
    );
    fixture.findings(
        &[
            step(
                "read",
                LINUX,
                &["cargo", "test", "-p", "fixture", "--test", "model"],
            ),
            step(
                "writer",
                LINUX,
                &["cargo", "build", "-p", "fixture", "--features", "gated"],
            ),
        ],
        true,
    )
}

#[test]
fn known_method_argument_mismatches_do_not_reach_unrelated_receivers() {
    for body in [
        "quiet.command();",
        "let _ = vec![quiet.command()];",
        "let _ = std::vec![quiet.command()];",
    ] {
        let library = METHODS.replace("quiet.command();", body);
        let actual = method_findings(&library);
        assert!(actual.is_empty(), "{body}: {actual:?}");
    }
    // A matching method remains a real executable consumer of the same slot.
    let actual = METHODS.replace("quiet.command();", "Loud.command(1);");
    assert_eq!(
        method_findings(&actual),
        ["read and writer: target/debug/tool"]
    );
}

#[test]
fn unknown_method_arity_and_expansions_keep_actual_writer_conflicts() {
    for library in [
        METHODS.replace("quiet.command();", "quiet.command(); Loud.command(1);"),
        METHODS.replace(
            "pub fn command(&self, job",
            "#[unknown] pub fn command(&self, job",
        ),
        METHODS.replace("job: usize)", "#[unknown] job: usize)"),
        METHODS.replace("job: usize)", "job: usize, ...)"),
        METHODS.replace("pub fn inspect()", "#[unknown] pub fn inspect()"),
        METHODS.replace("quiet.command();", "opaque!(quiet.command());"),
        METHODS.replace(
            "quiet.command();",
            "let _ = vec![opaque!(quiet.command())];",
        ),
        METHODS.replace("quiet.command();", "let _ = vec![quiet.command()];")
            + "\nmacro_rules! vec { ($($t:tt)*) => { Loud.command(1) } }",
        METHODS.replace(
            "quiet.command();",
            "let _ = vec![quiet.command(unknown())];",
        ),
        METHODS.replace("quiet.command();", "let _ = vec![quiet.command];"),
        METHODS.replace("quiet.command();", "#[unknown] quiet.command();"),
        METHODS.replace("quiet.command();", "fn nested() {} quiet.command();"),
        METHODS.replace(
            "quiet.command();",
            "#[unknown] match \"x\" { \"x\" => quiet.command(), _ => {} };",
        ),
        METHODS.replace(
            "quiet.command();",
            "match \"x\" { #[unknown] \"x\" => quiet.command(), _ => {} };",
        ),
    ] {
        assert_eq!(
            method_findings(&library),
            ["read and writer: target/debug/tool"],
            "{library}"
        );
    }
}

#[test]
fn canonical_catalog_command_keeps_row_method_and_rejects_session_job_method() {
    let live = Live::load();
    let program = &live.analysis.workspace.program;
    let find = |package: &str, module: &[&str], owner: Option<&str>, name: &str| {
        let found = program
            .ids()
            .filter(|id| {
                let compiled = &program.crates[id.0];
                let item = program.item(*id);
                compiled.package == package
                    && item.name == name
                    && item
                        .module
                        .iter()
                        .map(String::as_str)
                        .eq(module.iter().copied())
                    && owner.map_or(item.owners.is_empty(), |owner| {
                        item.owners.first().is_some_and(|name| name == owner)
                    })
                    && (package != "acacia-dev" || compiled.target == "acacia-dev")
            })
            .collect::<Vec<_>>();
        assert_eq!(found.len(), 1, "{package}::{module:?}::{owner:?}::{name}");
        found[0]
    };
    let caller = find("acacia-dev", &["step_catalog"], None, "row_step");
    let row = find("acacia-dev", &["rows"], Some("Row"), "command");
    let session = find(
        "acacia-editor-host",
        &["session_thread", "state"],
        Some("SessionState"),
        "command",
    );
    // The host is genuinely linked; receiver arity, not an artificial link cut,
    // excludes its one-job method from the actual zero-argument row calls.
    assert!(program.links(caller.0).contains(&session.0));
    let callees = program.callees(caller, &[], None, None);
    assert!(callees.contains(&row));
    assert!(!callees.contains(&session));
}
