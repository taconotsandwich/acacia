use super::*;

#[test]
fn filters_resolve_exactly_one_prepared_test_and_reject_missing_or_ambiguous_names() {
    let list =
        "alpha::cleanup: test\\nbeta::cleanup: test\\nalpha::cancel: test\\n3 tests, 0 benchmarks"
            .replace("\\n", "\n");
    assert_eq!(
        resolve_filter(&list, "alpha::cleanup").unwrap(),
        "alpha::cleanup"
    );
    assert_eq!(resolve_filter(&list, "cancel").unwrap(), "alpha::cancel");
    assert!(resolve_filter(&list, "cleanup").is_err());
    assert!(resolve_filter(&list, "missing").is_err());
}

#[test]
fn fixture_inventory_refuses_links_to_unretained_inputs() {
    let directory = tempfile::tempdir().unwrap();
    let nested = directory.path().join("nested");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("fixture"), "immutable input").unwrap();
    let mut files = Vec::new();
    visit(directory.path(), &mut |path| {
        files.push(path.to_owned());
        Ok(())
    })
    .unwrap();
    assert_eq!(files, [nested.join("fixture")]);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc/passwd", nested.join("external")).unwrap();
        assert!(visit(directory.path(), &mut |_| Ok(())).is_err());
    }
}
