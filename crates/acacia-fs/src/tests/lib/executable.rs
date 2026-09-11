use super::*;

fn write_executable(path: &Path) -> io::Result<()> {
    write_file(path, b"#!/bin/sh\nexit 0\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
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
    assert_eq!(
        find_executable_on("tool", Some(path)),
        Some(dir.join("tool"))
    );
    Ok(())
}

#[test]
fn empty_names_and_directory_lists_resolve_nothing() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    write_executable(&temp.path().join("tool"))?;

    assert_eq!(find_executable_in("", [temp.path()]), None);
    assert_eq!(
        find_executable_in("tool", std::iter::empty::<&Path>()),
        None
    );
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

fn run_lookup_case(case: &str) -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let output = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "tests::executable::lookup_subprocess",
            "--ignored",
            "--nocapture",
        ])
        .current_dir(temp.path())
        .env("ACACIA_FS_LOOKUP_CASE", case)
        .env_remove("PATH")
        .output()?;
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
            assert_eq!(
                find_executable_on("tool", Some(OsString::new())),
                Some("tool".into())
            );
        }
        "missing-path" => {
            write_executable(Path::new("tool"))?;
            assert_eq!(find_executable("tool"), None);
        }
        "tilde" => {
            write_executable(Path::new("~/bin/tool"))?;
            assert_eq!(
                find_executable_in("tool", ["~/bin"]),
                Some("~/bin/tool".into())
            );
        }
        #[cfg(unix)]
        "delimiter" => {
            write_executable(Path::new("first:second/tool"))?;
            assert_eq!(
                find_executable_in("tool", ["first:second"]),
                Some("first:second/tool".into()),
            );
        }
        unknown => panic!("unknown lookup case {unknown}"),
    }
    Ok(())
}
