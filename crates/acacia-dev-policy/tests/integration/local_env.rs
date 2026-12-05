//! Literal recipe defaults and this checkout's receipted local/ tools.

mod inventory;
mod pins;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod pkg_config;
mod reader;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// The local/ tool purposes .env names for Linux alone.
const LINUX_PURPOSES: [&str; 9] = [
    "PKG_CONFIG_PATH",
    "LD_LIBRARY_PATH",
    "C_INCLUDE_PATH",
    "LIBCLANG_PATH",
    "CLANG_RESOURCE_DIR",
    "ANDROID_HOME",
    "JAVA_HOME",
    "GRADLE_USER_HOME",
    "ANDROID_MAVEN_REPOSITORY",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn defaults() -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for line in fs::read_to_string(root().join(".env")).unwrap().lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').expect("KEY=value");
        assert!(
            values.insert(key.to_owned(), value.to_owned()).is_none(),
            "repeated {key}"
        );
    }
    values
}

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
             ACACIA_LOCAL_C_INCLUDE_PATH_LINUX=valgrind/5.0.0/include\n\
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
            "valgrind/5.0.0",
        ] {
            let folder = self.local().join(folder);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(".acacia-local"), "receipt").unwrap();
        }
    }

    fn command(&self, os: &str) -> Command {
        self.shell(
            os,
            r#"
before=$PATH
. "$1"
acacia_local_env "$2"
printf '%s\n' "${PATH%"$before"}" "${DOTNET_ROOT-unset}" "${ACACIA_CHROME_FOR_TESTING_PATH-unset}"
"#,
        )
    }

    fn shell(&self, os: &str, script: &str) -> Command {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/local-env");
        let mut command = super::line_endings::bash_command();
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("ACACIA_LOCAL_") {
                command.env_remove(key);
            }
        }
        command
            .args(["-ec", script, "local-env"])
            .arg(slashed(&source))
            .arg(slashed(&self.dir.path().join("checkout")))
            .env("BASH_ENV", slashed(&self.dir.path().join("startup.sh")))
            .env("LOCAL_OS", os)
            .env("LOCAL_DIR", slashed(&self.local()))
            .env("ACACIA_LOCAL_ROOT", slashed(&self.local()))
            .env_remove("ACACIA_CHECK_UNIT")
            .env_remove("ACACIA_CHROME_FOR_TESTING_PATH")
            .env_remove("DOTNET_ROOT")
            .env_remove("PKG_CONFIG")
            .env_remove("PKG_CONFIG_PATH")
            .env_remove("C_INCLUDE_PATH")
            .env_remove("LIBCLANG_PATH")
            .env_remove("ANDROID_HOME")
            .env_remove("ANDROID_SDK_ROOT")
            .env_remove("JAVA_HOME")
            .env_remove("GRADLE_USER_HOME")
            .env_remove("ACACIA_ANDROID_MAVEN_REPOSITORY")
            .env_remove("BINDGEN_EXTRA_CLANG_ARGS")
            .stdin(Stdio::null());
        command
    }
}

fn stdout(mut command: Command) -> String {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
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

#[test]
fn macos_selects_local_pkgconf_and_prepends_only_receipted_ffmpeg_metadata() {
    let checkout = Checkout::new();
    let root = checkout.dir.path().join("checkout");
    let mut defaults = fs::read_to_string(root.join(".env")).unwrap();
    defaults += "ACACIA_LOCAL_PKG_CONFIG_MACOS=pkgconf/5.0.0/bin/pkg-config\n\
                 ACACIA_LOCAL_PKG_CONFIG_PATH_MACOS=ffmpeg/6.0.0/lib/pkgconfig\n";
    fs::write(root.join(".env"), defaults).unwrap();
    for prefix in ["pkgconf/5.0.0", "ffmpeg/6.0.0"] {
        fs::create_dir_all(checkout.local().join(prefix)).unwrap();
        fs::write(checkout.local().join(prefix).join(".acacia-local"), "receipt").unwrap();
    }
    let script = r#". "$1"
acacia_local_env "$2"
printf '%s\n' "${PKG_CONFIG-unset}" "${PKG_CONFIG_PATH-unset}"
"#;
    let local = slashed(&checkout.local());
    let mut macos = checkout.shell("Darwin", script);
    macos.env("PKG_CONFIG_PATH", "/host/pkgconfig");
    assert_eq!(
        stdout(macos),
        format!("{local}/pkgconf/5.0.0/bin/pkg-config\n{local}/ffmpeg/6.0.0/lib/pkgconfig:/host/pkgconfig\n")
    );
    fs::remove_file(checkout.local().join("ffmpeg/6.0.0/.acacia-local")).unwrap();
    let mut missing = checkout.shell("Darwin", script);
    missing.env("PKG_CONFIG_PATH", "/host/pkgconfig");
    assert_eq!(
        stdout(missing),
        format!("{local}/pkgconf/5.0.0/bin/pkg-config\n/host/pkgconfig\n")
    );
    for (os, unit) in [("Linux", false), ("MINGW64_NT-10.0", false), ("Darwin", true)] {
        let mut other = checkout.shell(os, script);
        other
            .env("PKG_CONFIG", "/host/pkg-config")
            .env("PKG_CONFIG_PATH", "/host/pkgconfig");
        if os.starts_with("MINGW") {
            other.env("ACACIA_LOCAL_ROOT", "C:/local");
        }
        if unit {
            other.env("ACACIA_CHECK_UNIT", "1");
        }
        assert_eq!(stdout(other), "/host/pkg-config\n/host/pkgconfig\n");
    }
}

#[test]
fn linux_prepends_only_receipted_ffmpeg_libraries_and_metadata() {
    let checkout = Checkout::new();
    let root = checkout.dir.path().join("checkout");
    let mut defaults = fs::read_to_string(root.join(".env")).unwrap();
    defaults += "ACACIA_LOCAL_PKG_CONFIG_PATH_LINUX=ffmpeg/6.0.0/lib/pkgconfig\n\
                 ACACIA_LOCAL_LD_LIBRARY_PATH_LINUX=ffmpeg/6.0.0/lib\n";
    fs::write(root.join(".env"), defaults).unwrap();
    let script = r#". "$1"
acacia_local_env "$2"
printf '%s\n' "${PKG_CONFIG_PATH-unset}" "${LD_LIBRARY_PATH-unset}"
"#;
    let local = slashed(&checkout.local());
    let run = |os: &str| {
        let mut command = checkout.shell(os, script);
        command
            .env("PKG_CONFIG_PATH", "/host/pkgconfig")
            .env("LD_LIBRARY_PATH", "/host/lib");
        stdout(command)
    };
    assert_eq!(run("Linux"), "/host/pkgconfig\n/host/lib\n");
    fs::create_dir_all(checkout.local().join("ffmpeg/6.0.0")).unwrap();
    fs::write(checkout.local().join("ffmpeg/6.0.0/.acacia-local"), "receipt").unwrap();
    assert_eq!(
        run("Linux"),
        format!("{local}/ffmpeg/6.0.0/lib/pkgconfig:/host/pkgconfig\n{local}/ffmpeg/6.0.0/lib:/host/lib\n")
    );
    assert_eq!(run("Darwin"), "/host/pkgconfig\n/host/lib\n");
}

#[test]
fn linux_prepends_and_exports_only_receipted_client_headers() {
    let checkout = Checkout::new();
    let script = r#". "$1"
acacia_local_env "$2"
printenv C_INCLUDE_PATH || printf 'unset\n'
"#;
    assert_eq!(stdout(checkout.shell("Linux", script)), "unset\n");
    let mut missing = checkout.shell("Linux", script);
    missing.env("C_INCLUDE_PATH", "/host/include");
    assert_eq!(stdout(missing), "/host/include\n");
    checkout.fetch();
    let local = slashed(&checkout.local());
    assert_eq!(
        stdout(checkout.shell("Linux", script)),
        format!("{local}/valgrind/5.0.0/include\n")
    );
    let mut linux = checkout.shell("Linux", script);
    linux.env("C_INCLUDE_PATH", "/host/include:/extra/include");
    assert_eq!(
        stdout(linux),
        format!("{local}/valgrind/5.0.0/include:/host/include:/extra/include\n")
    );
    for (os, unit) in [("Darwin", false), ("MINGW64_NT-10.0", false), ("Linux", true)] {
        let mut other = checkout.shell(os, script);
        other.env("C_INCLUDE_PATH", "/host/include");
        if os.starts_with("MINGW") {
            other.env("ACACIA_LOCAL_ROOT", "C:/local");
        }
        if unit {
            other.env("ACACIA_CHECK_UNIT", "1");
        }
        assert_eq!(stdout(other), "/host/include\n");
    }
    fs::remove_file(checkout.local().join("valgrind/5.0.0/.acacia-local")).unwrap();
    assert_eq!(stdout(checkout.shell("Linux", script)), "unset\n");
    let mut unreceipted = checkout.shell("Linux", script);
    unreceipted.env("C_INCLUDE_PATH", "/host/include");
    assert_eq!(stdout(unreceipted), "/host/include\n");
}

#[test]
fn linux_points_bindgen_only_at_a_receipted_libclang_and_leaves_path_alone() {
    let checkout = Checkout::new();
    let root = checkout.dir.path().join("checkout");
    let mut defaults = fs::read_to_string(root.join(".env")).unwrap();
    defaults += "ACACIA_LOCAL_LIBCLANG_PATH_LINUX=libclang/6.0.0/lib\n";
    defaults += "ACACIA_LOCAL_CLANG_RESOURCE_DIR_LINUX=libclang/6.0.0/lib/clang/6\n";
    fs::write(root.join(".env"), defaults).unwrap();
    let script = r#"before=$PATH
. "$1"
acacia_local_env "$2"
printf '%s\n' "${LIBCLANG_PATH-unset}" "${BINDGEN_EXTRA_CLANG_ARGS-unset}" "${PATH%"$before"}"
"#;
    let host = |mut command: Command| {
        command
            .env("LIBCLANG_PATH", "/host/lib")
            .env("BINDGEN_EXTRA_CLANG_ARGS", "--sysroot=/host");
        command
    };
    assert_eq!(stdout(checkout.shell("Linux", script)), "unset\nunset\n\n");
    assert_eq!(
        stdout(host(checkout.shell("Linux", script))),
        "/host/lib\n--sysroot=/host\n\n"
    );
    let receipted = |local: &Path| {
        let libclang = local.join("libclang/6.0.0");
        fs::create_dir_all(&libclang).unwrap();
        fs::write(libclang.join(".acacia-local"), "receipt").unwrap();
    };
    receipted(&checkout.local());
    let local = slashed(&checkout.local());
    let resource = format!("'-resource-dir={local}/libclang/6.0.0/lib/clang/6'");
    assert_eq!(
        stdout(checkout.shell("Linux", script)),
        format!("{local}/libclang/6.0.0/lib\n{resource}\n\n")
    );
    // A host's own arguments follow, so they still win a clash.
    assert_eq!(
        stdout(host(checkout.shell("Linux", script))),
        format!("{local}/libclang/6.0.0/lib\n{resource} --sysroot=/host\n\n")
    );
    for (os, unit) in [("Darwin", false), ("MINGW64_NT-10.0", false), ("Linux", true)] {
        let mut other = host(checkout.shell(os, script));
        if os.starts_with("MINGW") {
            other.env("ACACIA_LOCAL_ROOT", "C:/local");
        }
        if unit {
            other.env("ACACIA_CHECK_UNIT", "1");
        }
        assert_eq!(stdout(other), "/host/lib\n--sysroot=/host\n\n", "{os}");
    }

    // A quote in the folder would end bindgen's word early.
    let quoted = checkout.dir.path().join("it's local");
    receipted(&quoted);
    let mut refused = checkout.shell("Linux", script);
    refused.env("ACACIA_LOCAL_ROOT", slashed(&quoted));
    let output = refused.output().unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
}

/// Linux names the receipted tool folder `folder` as `variable`, without
/// touching the path; .env names it by its purpose, the variable without an
/// `ACACIA_` prefix. Like DOTNET_ROOT, it replaces a host's own, which any of
/// `hosts` names, and the host's stays off Linux and on CI workers.
fn assert_linux_names_a_receipted_home(variable: &str, folder: &str, hosts: &[&str]) {
    let checkout = Checkout::new();
    let root = checkout.dir.path().join("checkout");
    let purpose = variable.strip_prefix("ACACIA_").unwrap_or(variable);
    let mut defaults = fs::read_to_string(root.join(".env")).unwrap();
    defaults += &format!("ACACIA_LOCAL_{purpose}_LINUX={folder}/\n");
    fs::write(root.join(".env"), defaults).unwrap();
    let script = format!(
        r#"before=$PATH
. "$1"
acacia_local_env "$2"
printf '%s\n' "${{{variable}-unset}}" "${{PATH%"$before"}}"
"#
    );
    let host = |name: &str| {
        let mut command = checkout.shell("Linux", &script);
        command.env(name, "/host/home");
        command
    };
    assert_eq!(stdout(checkout.shell("Linux", &script)), "unset\n\n", "{variable}");
    assert_eq!(stdout(host(variable)), "/host/home\n\n", "{variable}");
    let tool = checkout.local().join(folder);
    fs::create_dir_all(&tool).unwrap();
    fs::write(tool.join(".acacia-local"), "receipt").unwrap();
    let receipted = format!("{}/{folder}\n\n", slashed(&checkout.local()));
    assert_eq!(stdout(checkout.shell("Linux", &script)), receipted, "{variable}");
    for name in hosts {
        assert_eq!(stdout(host(name)), receipted, "{variable}: {name}");
    }
    for (os, unit) in [("Darwin", false), ("Linux", true)] {
        let mut other = checkout.shell(os, &script);
        other.env(variable, "/host/home");
        if unit {
            other.env("ACACIA_CHECK_UNIT", "1");
        }
        assert_eq!(stdout(other), "/host/home\n\n", "{variable}: {os}");
    }
}

#[test]
fn linux_names_a_receipted_sdk_root_as_the_android_home() {
    // Every Android lookup reads ANDROID_HOME before ANDROID_SDK_ROOT.
    let hosts = ["ANDROID_HOME", "ANDROID_SDK_ROOT"];
    let folder = "android-sdk-root/android-7_build-tools-7.0.0_ndk-7.0.0";
    assert_linux_names_a_receipted_home("ANDROID_HOME", folder, &hosts);
}

#[test]
fn linux_names_a_receipted_temurin_jdk_as_the_java_home() {
    assert_linux_names_a_receipted_home("JAVA_HOME", "temurin/7.0.0+1", &["JAVA_HOME"]);
}

#[test]
fn linux_names_a_receipted_gradle_as_the_gradle_user_home() {
    assert_linux_names_a_receipted_home("GRADLE_USER_HOME", "gradle/7.0.0", &["GRADLE_USER_HOME"]);
}

#[test]
fn linux_names_a_receipted_android_gradle_plugin_as_the_android_maven_repository() {
    let variable = "ACACIA_ANDROID_MAVEN_REPOSITORY";
    assert_linux_names_a_receipted_home(variable, "android-gradle-plugin/7.0.0", &[variable]);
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

    // What a recipe starts finds that folder too, even from a copied tree.
    let mut named = checkout.shell(
        "Linux",
        r#". "$1"
acacia_local_env "$2"
printenv ACACIA_LOCAL_ROOT
"#,
    );
    named.env_remove("ACACIA_LOCAL_ROOT");
    assert_eq!(stdout(named), format!("{}\n", local.display()));
}
