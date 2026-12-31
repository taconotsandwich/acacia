use super::*;

/// A directory that holds an executable file for each of `names`.
fn tools(names: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in names {
        let path = tool(&dir, name);
        std::fs::write(&path, "").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    dir
}

fn tool(dir: &tempfile::TempDir, name: &str) -> PathBuf {
    dir.path().join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

#[test]
fn a_windows_host_takes_the_plain_archiver_beside_its_prefixed_compiler() {
    let other = tools(&["ar"]);
    let mingw = tools(&["x86_64-w64-mingw32-gcc", "ar"]);
    let dirs = [other.path().to_owned(), mingw.path().to_owned()];

    assert_eq!(
        find_mingw_tool("x86_64-w64-mingw32-ar", &dirs, true),
        Some(tool(&mingw, "ar"))
    );
    assert_eq!(find_mingw_tool("x86_64-w64-mingw32-ar", &dirs, false), None);
    assert_eq!(find_mingw_tool("x86_64-w64-mingw32-ar", &dirs[..1], true), None);
}

#[test]
fn a_prefixed_tool_wins_over_a_plain_one_in_an_earlier_directory() {
    let native = tools(&["x86_64-w64-mingw32-gcc", "ar"]);
    let cross = tools(&["x86_64-w64-mingw32-ar"]);
    let dirs = [native.path().to_owned(), cross.path().to_owned()];

    assert_eq!(
        find_mingw_tool("x86_64-w64-mingw32-ar", &dirs, true),
        Some(tool(&cross, "x86_64-w64-mingw32-ar"))
    );
}

#[test]
fn a_missing_mingw_names_an_install_the_host_has() {
    let windows = mingw_install_advice("windows");
    assert!(windows.contains("WinLibs") && !windows.contains("brew"), "{windows}");
    assert!(mingw_install_advice("macos").contains("brew install mingw-w64"));
    let linux = mingw_install_advice("linux");
    assert!(linux.contains("mingw64-gcc-c++") && !linux.contains("brew"), "{linux}");

    let message = ToolchainError::MissingMinGwTool {
        name: "x86_64-w64-mingw32-gcc".to_owned(),
    }
    .to_string();
    assert!(message.contains("`x86_64-w64-mingw32-gcc`"), "{message}");
    assert!(
        message.ends_with(mingw_install_advice(std::env::consts::OS)),
        "{message}"
    );
}
