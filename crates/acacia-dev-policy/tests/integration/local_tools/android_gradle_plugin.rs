//! The Android Gradle plugin's Maven repository installs every file its list
//! names, each checked against its SHA-256, under the plugin version.

use super::*;

/// The fixture's listed files: the repository each comes from, its path and
/// its contents, served from the mirror by file name.
const FILES: [(&str, &str, &str); 3] = [
    (
        "google",
        "com/android/tools/build/gradle/1.0.0/gradle-1.0.0.jar",
        "plugin",
    ),
    (
        "google",
        "com/android/tools/build/gradle/1.0.0/gradle-1.0.0.pom",
        "<project/>",
    ),
    ("central", "com/google/guava/guava/1.0/guava-1.0.jar", "guava"),
];

const PLUGIN: &str = "com/android/tools/build/gradle/1.0.0/gradle-1.0.0.jar";

/// Puts the fixture's files on the mirror and lists them, under a header.
pub(super) fn pin(fixture: &Fixture) {
    let mut listing = "# The fixture's Maven files.\n".to_owned();
    for (repository, path, contents) in FILES {
        let name = path.rsplit('/').next().unwrap();
        fs::write(fixture.path("mirror").join(name), contents).unwrap();
        listing += &format!("{repository}\t{path}\t{}\n", fixture.digest("sha256", name));
    }
    fs::write(
        fixture.path("workspace/.config/vendor/android-gradle-plugin.tsv"),
        listing,
    )
    .unwrap();
}

#[test]
fn the_listed_files_install_as_one_maven_repository() {
    let fixture = Fixture::new();
    let host = "linux-x64";
    assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=android-gradle-plugin"]));
    let prefix = fixture.path("local/android-gradle-plugin/1.0.0");
    let mut expected = FILES
        .iter()
        .map(|(_, path, _)| (*path).to_owned())
        .collect::<BTreeSet<_>>();
    expected.insert(".acacia-local".to_owned());
    assert_eq!(tree(&prefix), expected);
    for (_, path, contents) in FILES {
        assert_eq!(fs::read_to_string(prefix.join(path)).unwrap(), contents);
    }
    let listing = fixture.path("workspace/.config/vendor/android-gradle-plugin.tsv");
    assert_eq!(
        fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
        format!(
            "android-gradle-plugin 1.0.0\n{host}\nandroid-gradle-plugin.tsv SHA256={}\n",
            sha256(&listing)
        )
    );
    assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
    let check = [
        "-DACACIA_LOCAL_TOOLS=android-gradle-plugin",
        "-DACACIA_LOCAL_CHECK_ONLY=ON",
    ];
    assert_success(&fixture.run(host, &check));

    fs::remove_file(prefix.join(PLUGIN)).unwrap();
    assert_stale(&fixture);
}

fn assert_stale(fixture: &Fixture) {
    let check = [
        "-DACACIA_LOCAL_TOOLS=android-gradle-plugin",
        "-DACACIA_LOCAL_CHECK_ONLY=ON",
    ];
    let stale = fixture.run("linux-x64", &check);
    assert_eq!(stale.status.code(), Some(1));
    assert!(
        message(&stale).contains("android-gradle-plugin 1.0.0: missing or stale"),
        "{}",
        stderr(&stale)
    );
}

#[test]
fn a_changed_list_is_a_stale_repository() {
    let fixture = Fixture::new();
    assert_success(&fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=android-gradle-plugin"]));
    let listing = fixture.path("workspace/.config/vendor/android-gradle-plugin.tsv");
    fs::write(&listing, fs::read_to_string(&listing).unwrap() + "# Another list.\n").unwrap();
    assert_stale(&fixture);
}

#[test]
fn a_changed_file_is_refused_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    fs::write(fixture.path("mirror/guava-1.0.jar"), "changed").unwrap();
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=android-gradle-plugin"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        message(&output).contains("android-gradle-plugin 1.0.0: guava-1.0.jar has SHA256"),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.path("local/android-gradle-plugin").exists());
    assert!(!fixture.path("local/.staging/android-gradle-plugin").exists());
}

#[test]
fn a_list_without_the_plugin_or_with_another_repository_is_refused() {
    for (row, refusal) in [
        (None, "lists no com.android.tools.build:gradle jar"),
        (Some("portal\tcom/example/a/1/a-1.jar\t"), "has a malformed row: portal"),
    ] {
        let fixture = Fixture::new();
        let listing = fixture.path("workspace/.config/vendor/android-gradle-plugin.tsv");
        let rows = fs::read_to_string(&listing).unwrap();
        let rows = match row {
            None => rows
                .lines()
                .filter(|line| !line.contains(PLUGIN))
                .map(|line| format!("{line}\n"))
                .collect(),
            Some(row) => format!("{rows}{row}{}\n", "0".repeat(64)),
        };
        fs::write(&listing, rows).unwrap();
        let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=android-gradle-plugin"]);
        assert_eq!(output.status.code(), Some(1), "{refusal}");
        assert!(message(&output).contains(refusal), "{}", stderr(&output));
        assert!(!fixture.path("local/android-gradle-plugin").exists());
        assert!(!fixture.path("local/.staging/android-gradle-plugin").exists());
    }
}

#[test]
fn the_repository_is_a_noop_off_linux_x64_in_both_modes() {
    let fixture = Fixture::new();
    for host in ["linux-arm64", "osx-arm64", "win-x64"] {
        for check in ["-DACACIA_LOCAL_CHECK_ONLY=OFF", "-DACACIA_LOCAL_CHECK_ONLY=ON"] {
            let output = fixture.run(host, &["-DACACIA_LOCAL_TOOLS=android-gradle-plugin", check]);
            assert_success(&output);
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("Skip android-gradle-plugin: Linux x64 only"),
                "{host}"
            );
            assert!(!fixture.path("local/android-gradle-plugin").exists());
        }
    }
}

/// The plugin version the generated project's build.gradle names.
fn android_build_plugin_version() -> String {
    let source =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-build/src/bundle/android.rs"))
            .unwrap();
    let marker = "id \"com.android.application\" version \"";
    let start = source
        .find(marker)
        .expect("acacia-build names the Android Gradle plugin")
        + marker.len();
    source[start..].split('"').next().unwrap().to_owned()
}

#[test]
fn the_pinned_list_holds_the_plugin_and_aapt2_the_android_build_resolves() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let listing = fs::read_to_string(root.join(".config/vendor/android-gradle-plugin.tsv")).unwrap();
    let mut paths = BTreeSet::new();
    for row in listing.lines().filter(|line| !line.starts_with('#')) {
        let fields = row.split('\t').collect::<Vec<_>>();
        assert_eq!(fields.len(), 3, "{row}");
        assert!(matches!(fields[0], "google" | "central"), "{row}");
        assert!(
            fields[2].len() == 64 && fields[2].bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')),
            "{row}"
        );
        assert!(paths.insert(fields[1]), "{} is listed twice", fields[1]);
    }
    let version = android_build_plugin_version();
    let marker = "com.android.application.gradle.plugin";
    for path in [
        format!("com/android/application/{marker}/{version}/{marker}-{version}.pom"),
        format!("com/android/tools/build/gradle/{version}/gradle-{version}.jar"),
    ] {
        assert!(paths.contains(path.as_str()), "{path}");
    }
    assert!(
        paths.iter().any(
            |path| path.starts_with(&format!("com/android/tools/build/aapt2/{version}-"))
                && path.ends_with("-linux.jar")
        ),
        "aapt2 {version} for Linux"
    );
}
