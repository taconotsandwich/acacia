//! Literal recipe defaults and this checkout's receipted local/ tools.

mod pins;
mod reader;

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

/// Forward slashes, as Bash on Windows reads them.
fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

struct Checkout {
    dir: tempfile::TempDir,
}

impl Checkout {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("checkout");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join(".env"),
            "ACACIA_LOCAL_PATH_MACOS=dotnet/1.0.0/:node/2.0.0/bin:jq/4.0.0/\n\
             ACACIA_LOCAL_DOTNET_ROOT_MACOS=dotnet/1.0.0/\n\
             ACACIA_LOCAL_CHROME_FOR_TESTING_PATH_MACOS=chrome-for-testing/3.0.0/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing\n\
             ACACIA_LOCAL_PATH_LINUX=dotnet/1.0.0/:node/2.0.0/bin:jq/4.0.0/\n\
             ACACIA_LOCAL_DOTNET_ROOT_LINUX=dotnet/1.0.0/\n\
             ACACIA_LOCAL_CHROME_FOR_TESTING_PATH_LINUX=chrome-for-testing/3.0.0/chrome\n\
             ACACIA_LOCAL_PATH_WINDOWS=dotnet/1.0.0/:node/2.0.0/:jq/4.0.0/\n\
             ACACIA_LOCAL_DOTNET_ROOT_WINDOWS=dotnet/1.0.0/\n\
             ACACIA_LOCAL_CHROME_FOR_TESTING_PATH_WINDOWS=chrome-for-testing/3.0.0/chrome.exe\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("startup.sh"),
            r#"
uname() { printf '%s\n' "$LOCAL_OS"; }
cygpath() {
    case "$1" in
    -u) [ "$2" = C:/local ] && printf '%s\n' "$LOCAL_DIR" ;;
    -w) printf 'W:%s\n' "$2" ;;
    esac
}
"#,
        )
        .unwrap();
        Self { dir }
    }

    fn local(&self) -> std::path::PathBuf {
        self.dir.path().join("local")
    }

    /// Fetches every pinned tool, and an older Node only another checkout pins.
    fn fetch(&self) {
        for folder in [
            "dotnet/1.0.0",
            "node/2.0.0",
            "node/1.9.0",
            "jq/4.0.0",
            "chrome-for-testing/3.0.0",
        ] {
            let folder = self.local().join(folder);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(".acacia-local"), "receipt").unwrap();
        }
    }

    fn command(&self, os: &str) -> Command {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/local-env");
        let mut command = super::line_endings::bash_command();
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("ACACIA_LOCAL_") {
                command.env_remove(key);
            }
        }
        command
            .args([
                "-ec",
                r#"
before=$PATH
. "$1"
acacia_local_env "$2"
printf '%s\n' "${PATH%"$before"}" "${DOTNET_ROOT-unset}" "${ACACIA_CHROME_FOR_TESTING_PATH-unset}"
"#,
                "local-env",
            ])
            .arg(slashed(&script))
            .arg(slashed(&self.dir.path().join("checkout")))
            .env("BASH_ENV", slashed(&self.dir.path().join("startup.sh")))
            .env("LOCAL_OS", os)
            .env("LOCAL_DIR", slashed(&self.local()))
            .env("ACACIA_LOCAL_ROOT", slashed(&self.local()))
            .env_remove("ACACIA_CHECK_UNIT")
            .env_remove("ACACIA_CHROME_FOR_TESTING_PATH")
            .env_remove("DOTNET_ROOT")
            .stdin(Stdio::null());
        command
    }
}

fn stdout(mut command: Command) -> String {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn pinned_tools_come_first_and_name_the_sdk_and_browser() {
    let checkout = Checkout::new();
    checkout.fetch();
    let local = slashed(&checkout.local());
    for (os, chrome) in [
        (
            "Darwin",
            "Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
        ),
        ("Linux", "chrome"),
    ] {
        assert_eq!(
            stdout(checkout.command(os)),
            format!(
                "{local}/dotnet/1.0.0:{local}/node/2.0.0/bin:{local}/jq/4.0.0:\n\
                 {local}/dotnet/1.0.0\n\
                 {local}/chrome-for-testing/3.0.0/{chrome}\n"
            )
        );
    }
}

#[test]
fn windows_keeps_path_entries_posix_and_converts_what_native_programs_read() {
    let checkout = Checkout::new();
    checkout.fetch();
    let local = slashed(&checkout.local());
    let mut command = checkout.command("MINGW64_NT-10.0");
    command.env("ACACIA_LOCAL_ROOT", "C:/local");
    assert_eq!(
        stdout(command),
        format!(
            "{local}/dotnet/1.0.0:{local}/node/2.0.0:{local}/jq/4.0.0:\n\
             W:{local}/dotnet/1.0.0\n\
             W:{local}/chrome-for-testing/3.0.0/chrome.exe\n"
        )
    );
}

#[test]
fn a_browser_the_developer_chose_is_kept() {
    let checkout = Checkout::new();
    checkout.fetch();
    let mut command = checkout.command("Linux");
    command.env("ACACIA_CHROME_FOR_TESTING_PATH", "/opt/chrome");
    assert!(stdout(command).ends_with("\n/opt/chrome\n"));
}

#[test]
fn nothing_changes_without_fetched_tools_or_on_ci_workers() {
    let checkout = Checkout::new();
    assert_eq!(stdout(checkout.command("Linux")), "\nunset\nunset\n");
    checkout.fetch();
    let mut command = checkout.command("Linux");
    command.env("ACACIA_CHECK_UNIT", "1");
    assert_eq!(stdout(command), "\nunset\nunset\n");
}

#[test]
fn another_pin_or_an_unreceipted_folder_never_counts() {
    let checkout = Checkout::new();
    checkout.fetch();
    fs::remove_file(checkout.local().join("node/2.0.0/.acacia-local")).unwrap();
    let local = slashed(&checkout.local());
    let output = stdout(checkout.command("Linux"));
    assert!(output.starts_with(&format!("{local}/dotnet/1.0.0:{local}/jq/4.0.0:\n")));
    assert!(!output.contains("node/"));
}

#[cfg(unix)]
#[test]
fn the_main_checkout_holds_local_by_default() {
    let checkout = Checkout::new();
    let root = checkout.dir.path().join("checkout");
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .arg(&root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .stdin(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
    let jq = root.join("local/jq/4.0.0");
    fs::create_dir_all(&jq).unwrap();
    fs::write(jq.join(".acacia-local"), "receipt").unwrap();
    let mut command = checkout.command("Linux");
    command.env_remove("ACACIA_LOCAL_ROOT");
    let local = fs::canonicalize(&root).unwrap().join("local");
    assert_eq!(
        stdout(command),
        format!("{}/jq/4.0.0:\nunset\nunset\n", local.display())
    );
}
