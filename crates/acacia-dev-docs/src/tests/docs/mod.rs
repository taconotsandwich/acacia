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
