use super::*;

fn split_lines(lines: &[&str]) -> Result<Body, RecipeError> {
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
        ".config/just/require-produced target/out.json",
    ])
    .unwrap();
    assert_eq!(body.unset, ["A", "B"]);
    assert_eq!(
        body.command,
        ["cargo", "test", "-p", "fixture", "--", "--exact", "a b", "", "ab cd"]
    );

    for check in [
        ".config/just/require-produced target/out",
        "cargo run -p acacia-dev-catalog --locked -- package-steps",
    ] {
        assert_eq!(command(&["cargo build", check]), ["cargo", "build"]);
    }

    assert_eq!(command(&["rm -f target/out"]), ["rm", "-f", "target/out"]);
    assert_eq!(
        command(&[".config/just/require-produced x"]),
        [".config/just/require-produced", "x"]
    );
    assert_eq!(
        command(&["cargo run -p acacia-dev-check -- feature-check cargo hack check -p fixture"]),
        ["cargo", "hack", "check", "-p", "fixture"]
    );
    assert_eq!(
        command(&["cargo run -p acacia-dev-check -- feature-check"]),
        ["cargo", "run", "-p", "acacia-dev-check", "--", "feature-check"]
    );
}

#[test]
fn a_body_rejects_what_it_cannot_model() {
    type Check = fn(&RecipeError) -> bool;
    let cases: &[(Vec<&str>, Check)] = &[
        (vec![], |e| matches!(e, RecipeError::BodyLineCount { .. })),
        (vec!["a", "b", "c", "d"], |e| {
            matches!(e, RecipeError::BodyLineCount { .. })
        }),
        (vec!["cargo build", "cargo test"], |e| {
            matches!(e, RecipeError::BodyShape { .. })
        }),
        (vec!["rm -f x", "cargo build", "cargo test"], |e| {
            matches!(e, RecipeError::BodyShape { .. })
        }),
        (
            vec!["cargo build", "cargo run --quiet -p acacia-dev-formal -- kani"],
            |e| matches!(e, RecipeError::BodyShape { .. }),
        ),
        (vec!["-cargo test"], |e| {
            matches!(e, RecipeError::IgnoredLineFailure { .. })
        }),
        (vec!["@-cargo test"], |e| {
            matches!(e, RecipeError::IgnoredLineFailure { .. })
        }),
        (vec!["cargo test \"x\""], |e| {
            matches!(e, RecipeError::UnsupportedShellChar { character: '"', .. })
        }),
        (vec!["cargo test $HOME"], |e| {
            matches!(e, RecipeError::UnsupportedShellChar { character: '$', .. })
        }),
        (vec!["cargo test; true"], |e| {
            matches!(e, RecipeError::UnsupportedShellChar { character: ';', .. })
        }),
        (vec!["cargo test && true"], |e| {
            matches!(e, RecipeError::UnsupportedShellChar { character: '&', .. })
        }),
        (vec!["cargo test | cat"], |e| {
            matches!(e, RecipeError::UnsupportedShellChar { character: '|', .. })
        }),
        (vec!["cargo test a\\ b"], |e| {
            matches!(e, RecipeError::UnsupportedShellChar { character: '\\', .. })
        }),
        (vec!["cargo test\tx"], |e| {
            matches!(e, RecipeError::UnsupportedShellChar { character: '\t', .. })
        }),
        (vec!["cargo test 'open"], |e| {
            matches!(e, RecipeError::UnclosedSingleQuote { .. })
        }),
        (vec![""], |e| matches!(e, RecipeError::MissingProgram { .. })),
        (vec!["env -u A"], |e| matches!(e, RecipeError::MissingProgram { .. })),
        (
            vec!["A=1 cargo test"],
            |e| matches!(e, RecipeError::InvalidProgramToken { token, .. } if token == "A=1"),
        ),
        (
            vec!["env A=1 cargo test"],
            |e| matches!(e, RecipeError::InvalidProgramToken { token, .. } if token == "A=1"),
        ),
        (
            vec!["env -i cargo test"],
            |e| matches!(e, RecipeError::InvalidProgramToken { token, .. } if token == "-i"),
        ),
    ];
    for (lines, check) in cases {
        let Err(error) = split_lines(lines) else {
            panic!("expected error for {lines:?}");
        };
        assert!(check(&error), "{lines:?}: {error}");
    }
}

#[test]
fn locked_wrappers_keep_the_payload_and_check_lines() {
    assert_eq!(
        command(&["cargo run -p acacia-dev-check --locked -- feature-check cargo hack check --locked -p fixture"]),
        ["cargo", "hack", "check", "--locked", "-p", "fixture"]
    );
    assert_eq!(
        command(&[
            "cargo build --locked",
            "cargo run -p acacia-dev-catalog --locked -- package-steps"
        ]),
        ["cargo", "build", "--locked"]
    );
}
