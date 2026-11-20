use super::*;

fn walk_with_budgets(root: &Path, options: WalkOptions) -> io::Result<Vec<PathBuf>> {
    let first = walk_files(root, options.threads(NonZeroUsize::MIN));
    for budget in [2, 4] {
        let actual = walk_files(root, options.threads(NonZeroUsize::new(budget).unwrap()));
        match (&first, &actual) {
            (Ok(expected), Ok(actual)) => assert_eq!(actual, expected),
            (Err(expected), Err(actual)) => {
                assert_eq!(actual.kind(), expected.kind());
                assert_eq!(actual.raw_os_error(), expected.raw_os_error());
            }
            _ => panic!("worker budget {budget} changed the result: {first:?} / {actual:?}"),
        }
    }
    first
}

#[test]
fn worker_buffers_collect_every_entry_before_global_sorting() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut expected = Vec::new();
    for directory in 0..24 {
        for file in 0..8 {
            let path = root.join(format!("dir-{directory}/nested/file-{file}"));
            write_file(&path, b"file")?;
            expected.push(path);
        }
    }
    write_file(&root.join("dir/file"), b"component sorting")?;
    expected.push(root.join("dir/file"));
    expected.sort();
    assert_eq!(walk_with_budgets(root, WalkOptions::default())?, expected);
    for budget in [1, 2, 4] {
        let mut actual = walk_files(
            root,
            WalkOptions::default()
                .unsorted()
                .threads(NonZeroUsize::new(budget).unwrap()),
        )?;
        actual.sort();
        assert_eq!(actual, expected);
    }
    Ok(())
}

#[test]
fn visitor_keeps_nested_io_errors_instead_of_its_partial_buffer() {
    for kind in [io::ErrorKind::NotFound, io::ErrorKind::PermissionDenied] {
        let (sender, results) = mpsc::channel();
        let mut visitor = FileVisitor {
            sender: &sender,
            symlinks: SymlinkPolicy::AsFile,
            root: Path::new("root"),
            walk_root: Path::new("root"),
            files: vec![PathBuf::from("root/already-collected")],
            error: None,
        };
        let error = ignore::Error::WithDepth {
            depth: 2,
            err: Box::new(ignore::Error::WithPath {
                path: PathBuf::from("root/nested"),
                err: Box::new(ignore::Error::Io(io::Error::new(kind, "nested failure"))),
            }),
        };
        assert_eq!(visitor.visit(Err(error)), WalkState::Quit);
        drop(visitor);
        let error = results.recv().unwrap().unwrap_err();
        assert_eq!(error.kind(), kind);
        assert_eq!(error.to_string(), "nested failure");
    }
}

#[test]
fn root_is_excluded_even_when_hidden_or_named_for_pruning() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join(".root");
    fs::create_dir(&root)?;
    let options = WalkOptions::default().skip_hidden().skip_dirs(&[".root"]);
    assert!(walk_with_budgets(&root, options)?.is_empty());
    write_file(&root.join("visible"), b"visible")?;
    assert_eq!(
        walk_with_budgets(&root, options)?,
        vec![root.join("visible")]
    );
    Ok(())
}

#[test]
fn file_roots_keep_read_dir_errors_even_with_missing_empty() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("file");
    write_file(&file, b"file")?;
    for root in [&file, &file.join("child"), &file.join("missing/child")] {
        let expected = fs::read_dir(root).unwrap_err();
        for options in [
            WalkOptions::default(),
            WalkOptions::default().missing_dir_empty(),
        ] {
            let error = walk_with_budgets(root, options).unwrap_err();
            assert_eq!(error.kind(), expected.kind());
            assert_eq!(error.raw_os_error(), expected.raw_os_error());
        }
    }
    Ok(())
}

#[test]
fn genuinely_missing_nested_roots_are_empty_with_every_worker_budget() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let absolute = temp.path().join("missing/child");
    let relative = Path::new(temp.path().file_name().unwrap()).join("missing/child");
    assert!(!relative.try_exists()?);
    for root in [&absolute, &relative] {
        assert!(walk_with_budgets(root, WalkOptions::default().missing_dir_empty())?.is_empty());
    }
    Ok(())
}

#[test]
fn ignore_files_are_collected_without_filtering_local_or_parent_entries() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    write_file(&temp.path().join(".ignore"), b"*\n")?;
    write_file(&temp.path().join(".gitignore"), b"*\n")?;
    let root = temp.path().join("root");
    let names = [
        ".git/info/exclude",
        ".gitignore",
        ".ignore",
        ".hidden/file.txt",
        "nested/.ignore",
        "nested/file.txt",
        "visible.txt",
    ];
    for name in names {
        write_file(&root.join(name), b"*\n[invalid\n")?;
    }
    let mut expected: Vec<_> = names.iter().map(|name| root.join(name)).collect();
    expected.sort();
    assert_eq!(walk_with_budgets(&root, WalkOptions::default())?, expected);
    assert_eq!(
        walk_with_budgets(&root, WalkOptions::default().skip_hidden())?,
        vec![root.join("nested/file.txt"), root.join("visible.txt")]
    );
    Ok(())
}

#[test]
fn pruning_uses_exact_directory_names_at_every_depth() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    for name in [
        "skip/a",
        "nested/skip/b",
        "skip-more/c",
        "nested/skip-more/d",
    ] {
        write_file(&root.join(name), b"file")?;
    }
    assert_eq!(
        walk_with_budgets(root, WalkOptions::default().skip_dirs(&["skip"]))?,
        vec![root.join("nested/skip-more/d"), root.join("skip-more/c")]
    );
    Ok(())
}

#[test]
fn relative_roots_keep_path_spelling_and_ignore_global_filters() -> io::Result<()> {
    const PROBE: &str = "ACACIA_FS_WALK_CONTRACT_PROBE";
    if std::env::var_os(PROBE).is_some() {
        for spelling in ["root", "./root//./", "-", "-/", "./-"] {
            let root = Path::new(spelling);
            let expected = fs::read_dir(root)?.next().unwrap()?.path();
            let actual = walk_with_budgets(root, WalkOptions::default())?;
            assert_eq!(actual.len(), 1);
            assert_eq!(actual[0].as_os_str(), expected.as_os_str());
        }
        return Ok(());
    }

    let temp = tempfile::tempdir()?;
    write_file(&temp.path().join("root/file.txt"), b"file")?;
    write_file(&temp.path().join("-/file.txt"), b"file")?;
    fs::create_dir(temp.path().join(".git"))?;
    let config = temp.path().join("config");
    write_file(&config.join("git/ignore"), b"*\n")?;
    let output = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "tests::walk_contract::relative_roots_keep_path_spelling_and_ignore_global_filters",
            "--nocapture",
        ])
        .current_dir(temp.path())
        .env(PROBE, "1")
        .env("HOME", temp.path())
        .env("XDG_CONFIG_HOME", &config)
        .output()?;
    assert!(output.status.success(), "{output:?}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlink_roots_follow_read_dir_for_every_policy() -> io::Result<()> {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir()?;
    write_file(&temp.path().join("target/nested/file"), b"file")?;
    symlink("target", temp.path().join("root"))?;
    symlink("target/nested/file", temp.path().join("file-link"))?;
    symlink("missing", temp.path().join("dangling"))?;
    symlink("loop", temp.path().join("loop"))?;
    for policy in [
        SymlinkPolicy::AsFile,
        SymlinkPolicy::Skip,
        SymlinkPolicy::Reject,
    ] {
        let options = WalkOptions::default().symlinks(policy);
        let root = temp.path().join("root");
        assert!(fs::read_dir(&root).is_ok());
        assert_eq!(
            walk_with_budgets(&root, options)?,
            vec![root.join("nested/file")]
        );
        for name in ["file-link", "dangling", "loop"] {
            let root = temp.path().join(name);
            let expected = fs::read_dir(&root).unwrap_err();
            let error = walk_with_budgets(&root, options).unwrap_err();
            assert_eq!(error.raw_os_error(), expected.raw_os_error());
            let result = walk_with_budgets(&root, options.missing_dir_empty());
            if expected.kind() == io::ErrorKind::NotFound {
                assert!(result?.is_empty());
            } else {
                assert_eq!(result.unwrap_err().raw_os_error(), expected.raw_os_error());
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn dangling_links_obey_policy_and_hidden_or_pruned_subtrees_are_skipped() -> io::Result<()> {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::create_dir(root.join(".hidden"))?;
    fs::create_dir_all(root.join("nested/skip"))?;
    symlink("missing", root.join(".hidden/link"))?;
    symlink("missing", root.join("nested/skip/link"))?;
    symlink("missing", root.join(".hidden-link"))?;
    let options = WalkOptions::default().skip_hidden().skip_dirs(&["skip"]);
    assert!(walk_with_budgets(root, options.symlinks(SymlinkPolicy::Reject))?.is_empty());
    let link = root.join("skip");
    symlink("missing", &link)?;
    assert_eq!(walk_with_budgets(root, options)?, vec![link.clone()]);
    assert!(walk_with_budgets(root, options.symlinks(SymlinkPolicy::Skip))?.is_empty());
    let error = walk_with_budgets(root, options.symlinks(SymlinkPolicy::Reject)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        error.to_string(),
        format!("noncanonical symlink `{}`", link.display())
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn non_utf8_paths_are_collected_and_hidden_names_are_skipped() -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;

    let temp = tempfile::tempdir()?;
    let root = temp.path().join(OsStr::from_bytes(b"root-\xff"));
    let file = root.join(OsStr::from_bytes(b"dir-\xfe/file-\xff"));
    let hidden = root.join(OsStr::from_bytes(b".\xff/file"));
    write_file(&file, b"file")?;
    write_file(&hidden, b"hidden")?;
    assert_eq!(
        walk_with_budgets(&root, WalkOptions::default())?,
        vec![hidden, file.clone()]
    );
    assert_eq!(
        walk_with_budgets(&root, WalkOptions::default().skip_hidden())?,
        vec![file]
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn non_regular_entries_are_collected() -> io::Result<()> {
    use std::os::unix::net::UnixListener;

    let temp = tempfile::tempdir_in("/tmp")?;
    let socket = temp.path().join("socket");
    let _listener = UnixListener::bind(&socket)?;
    assert_eq!(
        walk_with_budgets(temp.path(), WalkOptions::default())?,
        vec![socket]
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn unreadable_nested_directories_fail_without_returning_partial_results() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    write_file(&root.join("visible"), b"file")?;
    let blocked = root.join("nested/blocked");
    write_file(&blocked.join("file"), b"file")?;
    let permissions = fs::metadata(&blocked)?.permissions();
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o0))?;
    let readable = fs::read_dir(&blocked).is_ok();
    let result = walk_with_budgets(root, WalkOptions::default().missing_dir_empty());
    let pruned = walk_with_budgets(root, WalkOptions::default().skip_dirs(&["blocked"]));
    fs::set_permissions(&blocked, permissions)?;
    if !readable {
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }
    assert_eq!(pruned?, vec![root.join("visible")]);
    Ok(())
}
