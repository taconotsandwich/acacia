//! Temurin's JDK installs whole from its archive, once its release file names
//! the pinned version.

use super::*;

/// The archive name Temurin gives the pinned `1.0.0+1` JDK.
pub(super) const ARCHIVE: &str = "OpenJDK1U-jdk_x64_linux_hotspot_1.0.0_1.tar.gz";

/// A JDK archive under `jdk-1.0.0+1`, as Temurin's is, whose release file
/// names `runtime` as the runtime version.
pub(super) fn pack(fixture: &Fixture, name: &str, runtime: &str) {
    let release = format!("IMPLEMENTOR=\"Eclipse Adoptium\"\nJAVA_RUNTIME_VERSION=\"{runtime}\"\n");
    fixture.pack(
        name,
        &[
            ("jdk-1.0.0+1/bin/java", "java"),
            ("jdk-1.0.0+1/lib/modules", "modules"),
            ("jdk-1.0.0+1/release", release.as_str()),
        ],
        &[],
    );
}

#[test]
fn temurin_installs_whole_with_a_receipt() {
    let fixture = Fixture::new();
    let host = "linux-x64";
    assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=temurin"]));
    let prefix = fixture.path("local/temurin/1.0.0+1");
    assert_eq!(
        tree(&prefix),
        BTreeSet::from([
            ".acacia-local".to_owned(),
            "bin/java".to_owned(),
            "lib/modules".to_owned(),
            "release".to_owned(),
        ])
    );
    assert_eq!(
        fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
        format!(
            "temurin 1.0.0+1\n{host}\nSHA256={}\n",
            fixture.digest("sha256", ARCHIVE)
        )
    );
    assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
    let check = ["-DACACIA_LOCAL_TOOLS=temurin", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
    assert_success(&fixture.run(host, &check));

    fs::remove_file(prefix.join("bin/java")).unwrap();
    let stale = fixture.run(host, &check);
    assert_eq!(stale.status.code(), Some(1));
    assert!(
        message(&stale).contains("temurin 1.0.0+1: missing or stale"),
        "{}",
        stderr(&stale)
    );
}

#[test]
fn a_temurin_archive_of_another_release_is_refused_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    let pins = fixture.path("workspace/.config/dev-tools.toml");
    let pinned = fixture.digest("sha256", ARCHIVE);
    pack(&fixture, ARCHIVE, "2.0.0+1");
    let other = fixture.digest("sha256", ARCHIVE);
    fs::write(&pins, fs::read_to_string(&pins).unwrap().replace(&pinned, &other)).unwrap();
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=temurin"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        message(&output).contains(&format!("temurin 1.0.0+1: {ARCHIVE} is JDK 2.0.0+1")),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.path("local/temurin").exists());
    assert!(!fixture.path("local/.staging/temurin").exists());
}

#[test]
fn temurin_is_a_noop_off_linux_x64_in_both_modes() {
    let fixture = Fixture::new();
    for host in ["linux-arm64", "osx-arm64", "win-x64"] {
        for check in ["-DACACIA_LOCAL_CHECK_ONLY=OFF", "-DACACIA_LOCAL_CHECK_ONLY=ON"] {
            let output = fixture.run(host, &["-DACACIA_LOCAL_TOOLS=temurin", check]);
            assert_success(&output);
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("Skip temurin: Linux x64 only"),
                "{host}"
            );
            assert!(!fixture.path("local/temurin").exists());
        }
    }
}
