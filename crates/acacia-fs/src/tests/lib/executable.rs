use super::*;

fn write_executable(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    #[cfg(windows)]
    fs::copy(std::env::current_exe()?, path)?;
    #[cfg(unix)]
    crate::test_support::write_executable(path, "#!/bin/sh\nexit 0\n");
    #[cfg(not(any(unix, windows)))]
    write_file(path, b"#!/bin/sh\nexit 0\n")?;
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_support_write_executable_creates_runnable_file() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir()?;
    let script = temp.path().join("run.sh");
    crate::test_support::write_executable(&script, "#!/bin/sh\nexit 42\n");

    assert_eq!(fs::read_to_string(&script)?, "#!/bin/sh\nexit 42\n");
    assert_eq!(fs::metadata(&script)?.permissions().mode() & 0o777, 0o755);
    let status = std::process::Command::new(&script).status()?;
    assert_eq!(status.code(), Some(42));
    Ok(())
}

/// Two sibling directories that both hold an executable named `tool`.
fn competing_tool_dirs(root: &Path) -> io::Result<(PathBuf, PathBuf)> {
    let first = root.join("first");
    let second = root.join("second");
    write_executable(&first.join("tool"))?;
    write_executable(&second.join("tool"))?;
    Ok((first, second))
}

#[test]
fn find_executable_in_takes_the_first_matching_directory() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let empty = temp.path().join("empty");
    fs::create_dir(&empty)?;
    let (first, second) = competing_tool_dirs(temp.path())?;

    assert_eq!(
        find_executable_in("tool", [empty.clone(), first.clone(), second]),
        Some(first.join("tool"))
    );
    assert_eq!(find_executable_in("tool", [empty]), None);
    Ok(())
}

#[test]
fn find_executable_in_follows_the_given_directory_order() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let (first, second) = competing_tool_dirs(temp.path())?;

    assert_eq!(
        find_executable_in("tool", [first.clone(), second.clone()]),
        Some(first.join("tool"))
    );
    assert_eq!(
        find_executable_in("tool", [second.clone(), first]),
        Some(second.join("tool"))
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn find_executable_in_skips_a_file_without_an_executable_bit() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let plain = temp.path().join("plain");
    let executable = temp.path().join("executable");
    write_file(&plain.join("tool"), b"readable, not runnable")?;
    write_executable(&executable.join("tool"))?;

    assert_eq!(find_executable_in("tool", [plain.clone()]), None);
    assert_eq!(
        find_executable_in("tool", [plain, executable.clone()]),
        Some(executable.join("tool"))
    );
    Ok(())
}

#[test]
fn find_executable_in_skips_a_directory_named_like_the_tool() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let shadowed = temp.path().join("shadowed");
    let executable = temp.path().join("executable");
    // A directory carries the executable mode bit; only the regular-file test
    // keeps it out of the result.
    fs::create_dir_all(shadowed.join("tool"))?;
    write_executable(&executable.join("tool"))?;

    assert_eq!(find_executable_in("tool", [shadowed.clone()]), None);
    assert_eq!(
        find_executable_in("tool", [shadowed, executable.clone()]),
        Some(executable.join("tool"))
    );
    Ok(())
}

#[test]
fn find_executable_in_rejects_a_name_holding_a_separator() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("root");
    write_executable(&root.join("nested/tool"))?;

    assert_eq!(find_executable_in("nested/tool", [root.clone()]), None);
    assert_eq!(
        find_executable_in("tool", [root.join("nested")]),
        Some(root.join("nested/tool"))
    );
    Ok(())
}

#[test]
fn find_executable_resolves_nothing_without_path() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("bin");
    write_executable(&dir.join("tool"))?;
    let path = std::env::join_paths([&dir]).expect("a temp dir is a valid PATH entry");

    assert_eq!(find_executable_on("tool", None), None);
    assert_eq!(find_executable_on("tool", Some(path)), Some(dir.join("tool")));
    Ok(())
}

#[test]
fn empty_names_and_directory_lists_resolve_nothing() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    write_executable(&temp.path().join("tool"))?;

    assert_eq!(find_executable_in("", [temp.path()]), None);
    assert_eq!(find_executable_in("tool", std::iter::empty::<&Path>()), None);
    Ok(())
}

#[test]
fn explicit_relative_directories_keep_their_spelling() -> io::Result<()> {
    run_lookup_case("relative")
}

#[test]
fn empty_search_directory_and_empty_path_search_the_current_directory() -> io::Result<()> {
    run_lookup_case("empty-path")
}

#[test]
fn missing_path_does_not_search_the_current_directory() -> io::Result<()> {
    run_lookup_case("missing-path")
}

#[test]
fn explicit_tilde_directory_is_literal() -> io::Result<()> {
    run_lookup_case("tilde")
}

#[cfg(unix)]
#[test]
fn explicit_directory_can_contain_the_path_delimiter() -> io::Result<()> {
    run_lookup_case("delimiter")
}

#[cfg(unix)]
#[test]
fn executable_symlinks_are_followed_without_canonicalizing_the_result() -> io::Result<()> {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir()?;
    let target = temp.path().join("real-tool");
    let bin = temp.path().join("bin");
    fs::create_dir(&bin)?;
    write_executable(&target)?;
    symlink(&target, bin.join("tool"))?;

    assert_eq!(find_executable_in("tool", [&bin]), Some(bin.join("tool")));
    fs::remove_file(&target)?;
    assert_eq!(find_executable_in("tool", [&bin]), None);
    let fallback = temp.path().join("fallback");
    write_executable(&fallback.join("tool"))?;
    assert_eq!(
        find_executable_in("tool", [&bin, &fallback]),
        Some(fallback.join("tool"))
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_extensions_follow_pathext_order() -> io::Result<()> {
    run_lookup_case("extension-order")
}

#[cfg(windows)]
#[test]
fn windows_directory_order_takes_precedence_over_extension_order() -> io::Result<()> {
    run_lookup_case("windows-directory-order")
}

#[cfg(windows)]
#[test]
fn windows_lookup_rejects_backslash_separators() {
    assert_eq!(find_executable_in("nested\\tool", ["."]), None);
}

#[cfg(windows)]
#[test]
fn windows_lookup_rejects_drive_prefixed_names() {
    assert_eq!(find_executable_in("C:tool.exe", ["D:\\tools"]), None);
}

#[cfg(windows)]
#[test]
fn windows_lookup_uses_only_configured_extensions() -> io::Result<()> {
    run_lookup_case("missing-pathext")?;
    run_lookup_case("empty-pathext")
}

#[cfg(windows)]
#[test]
fn windows_extensionless_files_must_be_executable() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    write_file(&temp.path().join("tool"), b"not an executable")?;
    assert_eq!(find_executable_in("tool", [temp.path()]), None);
    write_executable(&temp.path().join("tool"))?;
    assert_eq!(
        find_executable_in("tool", [temp.path()]),
        Some(temp.path().join("tool"))
    );
    Ok(())
}

fn run_lookup_case(case: &str) -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command
        .args([
            "--exact",
            "tests::executable::lookup_subprocess",
            "--ignored",
            "--nocapture",
        ])
        .current_dir(temp.path())
        .env("ACACIA_FS_LOOKUP_CASE", case)
        .env("PATHEXT", ".cmd;.exe")
        .env_remove("PATH");
    match case {
        "missing-pathext" => {
            command.env_remove("PATHEXT");
        }
        "empty-pathext" => {
            command.env("PATHEXT", "");
        }
        _ => {}
    }
    let output = command.output()?;
    assert!(
        output.status.success(),
        "lookup case {case}:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    Ok(())
}

#[test]
#[ignore = "isolated executable lookup subprocess"]
fn lookup_subprocess() -> io::Result<()> {
    let case = std::env::var("ACACIA_FS_LOOKUP_CASE").expect("lookup case");
    match case.as_str() {
        "relative" => {
            write_executable(Path::new("first/tool"))?;
            write_executable(Path::new("second/tool"))?;
            assert_eq!(
                find_executable_in("tool", ["empty", "./first", "second"]),
                Some(PathBuf::from("./first/tool")),
            );
        }
        "empty-path" => {
            write_executable(Path::new("tool"))?;
            assert_eq!(find_executable_in("tool", [""]), Some("tool".into()));
            assert_eq!(find_executable_on("tool", Some(OsString::new())), Some("tool".into()));
        }
        "missing-path" => {
            write_executable(Path::new("tool"))?;
            assert_eq!(find_executable("tool"), None);
        }
        "tilde" => {
            write_executable(Path::new("~/bin/tool"))?;
            assert_eq!(find_executable_in("tool", ["~/bin"]), Some("~/bin/tool".into()));
        }
        #[cfg(unix)]
        "delimiter" => {
            write_executable(Path::new("first:second/tool"))?;
            assert_eq!(
                find_executable_in("tool", ["first:second"]),
                Some("first:second/tool".into()),
            );
        }
        #[cfg(windows)]
        "extension-order" => {
            write_file(Path::new("bin/tool.cmd"), b"@exit /b 0\r\n")?;
            write_executable(Path::new("bin/tool.exe"))?;
            assert_eq!(find_executable_in("tool", ["bin"]), Some("bin/tool.cmd".into()));
            assert_eq!(find_executable_in("tool.exe", ["bin"]), Some("bin/tool.exe".into()));
        }
        #[cfg(windows)]
        "missing-pathext" | "empty-pathext" => {
            write_executable(Path::new("bin/tool.exe"))?;
            assert_eq!(find_executable_in("tool", ["bin"]), None);
            assert_eq!(find_executable_in("tool.exe", ["bin"]), Some("bin/tool.exe".into()));
        }
        #[cfg(windows)]
        "windows-directory-order" => {
            write_executable(Path::new("first/tool.exe"))?;
            write_file(Path::new("second/tool.cmd"), b"@exit /b 0\r\n")?;
            assert_eq!(
                find_executable_in("tool", ["first", "second"]),
                Some("first/tool.exe".into()),
            );
        }
        unknown => panic!("unknown lookup case {unknown}"),
    }
    Ok(())
}
