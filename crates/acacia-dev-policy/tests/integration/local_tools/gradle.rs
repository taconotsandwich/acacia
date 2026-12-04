//! The Gradle the Android wrapper pins installs as a Gradle user home: its
//! distribution where the wrapper unpacks one, beside the wrapper's marker,
//! with the init script that points a build at the Android Maven repository.

use super::*;

/// The distribution URL the fixture's wrapper names.
const URL: &str = "https://services.gradle.org/distributions/gradle-1.0.0-bin.zip";

/// Where the wrapper looks for that URL's distribution: the base-36 MD5 of the
/// URL, as the wrapper computes it.
const DIST: &str = "wrapper/dists/gradle-1.0.0-bin/eh0ikz0om8wp1w98f7rr6g8ro";

const PROPERTIES: &str = "workspace/crates/acacia-build/src/bundle/android/gradle-wrapper/gradle-wrapper.properties";

/// A Gradle zip under `top`, as the release's is under `gradle-<version>`.
pub(super) fn pack(fixture: &Fixture, top: &str) {
    let launcher = format!("{top}/bin/gradle");
    let library = format!("{top}/lib/gradle-launcher.jar");
    fixture.pack(
        "gradle-1.0.0-bin.zip",
        &[(launcher.as_str(), "gradle"), (library.as_str(), "launcher")],
        &[],
    );
}

/// Writes the wrapper properties that pin the mirror's Gradle zip.
pub(super) fn pin(fixture: &Fixture) {
    let properties = fixture.path(PROPERTIES);
    fs::create_dir_all(properties.parent().unwrap()).unwrap();
    fs::write(
        properties,
        format!(
            "distributionBase=GRADLE_USER_HOME\n\
             distributionPath=wrapper/dists\n\
             distributionSha256Sum={}\n\
             distributionUrl={}\n",
            fixture.digest("sha256", "gradle-1.0.0-bin.zip"),
            URL.replace(':', "\\:")
        ),
    )
    .unwrap();
}

#[test]
fn gradle_installs_as_the_user_home_its_wrapper_reads() {
    let fixture = Fixture::new();
    let host = "linux-x64";
    assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=gradle"]));
    let prefix = fixture.path("local/gradle/1.0.0");
    assert_eq!(
        tree(&prefix),
        BTreeSet::from([
            ".acacia-local".to_owned(),
            "init.d/android-maven.gradle".to_owned(),
            format!("{DIST}/gradle-1.0.0-bin.zip.ok"),
            format!("{DIST}/gradle-1.0.0/bin/gradle"),
            format!("{DIST}/gradle-1.0.0/lib/gradle-launcher.jar"),
        ])
    );
    let init = fixture.path("workspace/.config/vendor/android-maven.gradle");
    assert_eq!(
        fs::read(prefix.join("init.d/android-maven.gradle")).unwrap(),
        fs::read(&init).unwrap()
    );
    assert_eq!(
        fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
        format!(
            "gradle 1.0.0\n{host}\nSHA256={}\ninit.d/android-maven.gradle SHA256={}\n",
            fixture.digest("sha256", "gradle-1.0.0-bin.zip"),
            sha256(&init)
        )
    );
    assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
    let check = ["-DACACIA_LOCAL_TOOLS=gradle", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
    assert_success(&fixture.run(host, &check));

    fs::remove_file(prefix.join(format!("{DIST}/gradle-1.0.0/bin/gradle"))).unwrap();
    let stale = fixture.run(host, &check);
    assert_eq!(stale.status.code(), Some(1));
    assert!(
        message(&stale).contains("gradle 1.0.0: missing or stale"),
        "{}",
        stderr(&stale)
    );
}

#[test]
fn a_gradle_zip_without_the_pinned_distribution_is_refused_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    pack(&fixture, "gradle-2.0.0");
    pin(&fixture);
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=gradle"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        message(&output).contains("gradle 1.0.0: gradle-1.0.0-bin.zip holds no gradle-1.0.0/bin/gradle"),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.path("local/gradle").exists());
    assert!(!fixture.path("local/.staging/gradle").exists());
}

#[test]
fn wrapper_properties_without_a_checksum_are_refused() {
    let fixture = Fixture::new();
    let properties = fixture.path(PROPERTIES);
    let pinned = fs::read_to_string(&properties)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("distributionSha256Sum="))
        .map(|line| format!("{line}\n"))
        .collect::<String>();
    fs::write(&properties, pinned).unwrap();
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=gradle"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        message(&output).contains("pins no Gradle -bin distribution and its SHA-256"),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.path("local/gradle").exists());
    assert!(!fixture.path("local/.staging/gradle").exists());
}

#[test]
fn gradle_is_a_noop_off_linux_x64_in_both_modes() {
    let fixture = Fixture::new();
    for host in ["linux-arm64", "osx-arm64", "win-x64"] {
        for check in ["-DACACIA_LOCAL_CHECK_ONLY=OFF", "-DACACIA_LOCAL_CHECK_ONLY=ON"] {
            let output = fixture.run(host, &["-DACACIA_LOCAL_TOOLS=gradle", check]);
            assert_success(&output);
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("Skip gradle: Linux x64 only"),
                "{host}"
            );
            assert!(!fixture.path("local/gradle").exists());
        }
    }
}
