use super::*;

#[test]
fn stray_arguments_are_refused_before_any_work() {
    assert_eq!(
        docs(vec!["unexpected".to_string()]),
        Err("usage: just docs".to_string())
    );
}

#[test]
fn mdbook_must_be_the_pinned_version() {
    assert_eq!(check_mdbook("0.5.4", "mdbook v0.5.4"), Ok(()));
    for found in ["mdbook v0.4.52", "No such file or directory (os error 2)"] {
        let error = check_mdbook("0.5.4", found).unwrap_err();
        assert!(error.contains(found), "{error}");
        assert!(
            error.contains("cargo install mdbook --version 0.5.4 --locked"),
            "{error}"
        );
    }
}

#[test]
fn main_exits_nonzero_on_stray_arguments() -> std::process::ExitCode {
    if std::env::var_os("ACACIA_TEST_DOCS_MAIN").is_some() {
        return crate::main();
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .env("ACACIA_TEST_DOCS_MAIN", "1")
        .args([
            "--exact",
            "docs::tests::main_exits_nonzero_on_stray_arguments",
            "--nocapture",
        ])
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "main succeeded unexpectedly on stray arguments"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("usage: just docs"), "{stderr}");
    std::process::ExitCode::SUCCESS
}
