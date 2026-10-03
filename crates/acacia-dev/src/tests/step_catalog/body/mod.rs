use super::*;

fn split_lines(lines: &[&str]) -> Result<Body, String> {
    split("recipe `verify::fixture`", lines)
}

fn command(lines: &[&str]) -> Vec<String> {
    split_lines(lines).unwrap().command
}

#[test]
fn a_body_is_an_output_cleanup_a_tool_line_and_a_check() {
    let body = split_lines(&[
        "rm -f target/out.json",
        "@env -u A -u B cargo test -p fixture -- --exact 'a b' '' a'b c'd",
        "cargo run --quiet -p acacia-dev -- dotnet-trx target/out.trx",
    ])
    .unwrap();
    assert_eq!(body.unset, ["A", "B"]);
    assert_eq!(
        body.command,
        ["cargo", "test", "-p", "fixture", "--", "--exact", "a b", "", "ab cd"]
    );

    for check in ["dotnet-trx", "acceptance-partition", "produced-artifacts"] {
        let check = format!("cargo run --quiet -p acacia-dev -- {check} target/out");
        assert_eq!(command(&["cargo build", &check]), ["cargo", "build"]);
    }

    assert_eq!(command(&["rm -f target/out"]), ["rm", "-f", "target/out"]);
    assert_eq!(
        command(&["cargo run --quiet -p acacia-dev -- produced-artifacts x"]),
        [
            "cargo",
            "run",
            "--quiet",
            "-p",
            "acacia-dev",
            "--",
            "produced-artifacts",
            "x"
        ]
    );
    assert_eq!(
        command(&["cargo run -p acacia-dev -- feature-check cargo hack check -p fixture"]),
        ["cargo", "hack", "check", "-p", "fixture"]
    );
    assert_eq!(
        command(&["cargo run -p acacia-dev -- feature-check"]),
        ["cargo", "run", "-p", "acacia-dev", "--", "feature-check"]
    );
}

#[test]
fn a_body_rejects_what_it_cannot_model() {
    for (lines, expected) in [
        (vec![], "one to three lines"),
        (vec!["a", "b", "c", "d"], "one to three lines"),
        (vec!["cargo build", "cargo test"], "one tool line"),
        (
            vec!["rm -f x", "cargo build", "cargo test"],
            "one tool line",
        ),
        (
            vec!["cargo build", "cargo run --quiet -p acacia-dev -- kani"],
            "one tool line",
        ),
        (vec!["-cargo test"], "may not ignore its failure"),
        (vec!["@-cargo test"], "may not ignore its failure"),
        (vec!["cargo test \"x\""], "`\"` outside single quotes"),
        (vec!["cargo test $HOME"], "`$` outside single quotes"),
        (vec!["cargo test; true"], "`;` outside single quotes"),
        (vec!["cargo test && true"], "`&` outside single quotes"),
        (vec!["cargo test | cat"], "`|` outside single quotes"),
        (vec!["cargo test a\\ b"], "`\\` outside single quotes"),
        (vec!["cargo test\tx"], "outside single quotes"),
        (vec!["cargo test 'open"], "single quote is not closed"),
        (vec![""], "runs a program"),
        (vec!["env -u A"], "runs a program"),
        (vec!["A=1 cargo test"], "with env attributes"),
        (vec!["env A=1 cargo test"], "with env attributes"),
        (vec!["env -i cargo test"], "with env attributes"),
    ] {
        let error = split_lines(&lines).err().unwrap_or_default();
        assert!(error.contains(expected), "{lines:?}: {error}");
    }
}
