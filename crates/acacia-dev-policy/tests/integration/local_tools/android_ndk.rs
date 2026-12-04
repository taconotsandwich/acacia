//! The Android NDK installs as the SDK root its lookups search: the pinned
//! NDK under `ndk/<version>` and the Android SDK License file the user
//! accepted.

use super::*;

const PREBUILT: &str = "toolchains/llvm/prebuilt/linux-x86_64/bin";

/// An NDK zip under `android-ndk-r1`, the top folder its name gives, whose
/// `source.properties` names `revision` and whose `clang` links to the
/// versioned driver, as the release's does.
pub(super) fn pack(fixture: &Fixture, name: &str, revision: &str) {
    let top = name.trim_end_matches("-linux.zip");
    let properties = format!("{top}/source.properties");
    let driver = format!("{top}/{PREBUILT}/clang-1");
    let link = format!("{top}/{PREBUILT}/clang");
    let contents = format!("Pkg.Desc = Android NDK\nPkg.Revision = {revision}\n");
    fixture.pack(
        name,
        &[
            (properties.as_str(), contents.as_str()),
            (driver.as_str(), driver.as_str()),
        ],
        &[(link.as_str(), "clang-1")],
    );
}

#[test]
fn the_ndk_installs_as_an_sdk_root_with_its_license() {
    let fixture = Fixture::new();
    let host = "linux-x64";
    assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=android-ndk"]));
    let prefix = fixture.path("local/android-ndk/1.0.0");
    let link = match cfg!(unix) {
        true => format!("ndk/1.0.0/{PREBUILT}/clang -> clang-1"),
        false => format!("ndk/1.0.0/{PREBUILT}/clang"),
    };
    assert_eq!(
        tree(&prefix),
        BTreeSet::from([
            ".acacia-local".to_owned(),
            "licenses/android-sdk-license".to_owned(),
            "ndk/1.0.0/source.properties".to_owned(),
            format!("ndk/1.0.0/{PREBUILT}/clang-1"),
            link,
        ])
    );
    assert_eq!(
        fs::read_to_string(prefix.join("licenses/android-sdk-license")).unwrap(),
        "\n24333f8a63b6825ea9c5514f83c2829b004d1fee"
    );
    assert_eq!(
        fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
        format!(
            "android-ndk 1.0.0\n{host}\nSHA256={}\nlicense=24333f8a63b6825ea9c5514f83c2829b004d1fee\n",
            fixture.digest("sha256", "android-ndk-r1-linux.zip")
        )
    );
    assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
    let check = ["-DACACIA_LOCAL_TOOLS=android-ndk", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
    assert_success(&fixture.run(host, &check));

    // A receipt alone does not make the NDK present: on Unix the driver link
    // dangles once the versioned driver is gone.
    fs::remove_file(prefix.join(format!("ndk/1.0.0/{PREBUILT}/clang-1"))).unwrap();
    if !cfg!(unix) {
        fs::remove_file(prefix.join(format!("ndk/1.0.0/{PREBUILT}/clang"))).unwrap();
    }
    let stale = fixture.run(host, &check);
    assert_eq!(stale.status.code(), Some(1));
    assert!(
        stderr(&stale).contains("android-ndk 1.0.0: missing or stale"),
        "{}",
        stderr(&stale)
    );
}

#[test]
fn an_ndk_zip_of_another_revision_is_refused_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    pack(&fixture, "android-ndk-r2-linux.zip", "2.0.0");
    let pins = fixture.path("workspace/.config/dev-tools.toml");
    let pinned = fs::read_to_string(&pins)
        .unwrap()
        .replace("android-ndk-r1-linux.zip", "android-ndk-r2-linux.zip")
        .replace(
            &fixture.digest("sha256", "android-ndk-r1-linux.zip"),
            &fixture.digest("sha256", "android-ndk-r2-linux.zip"),
        );
    fs::write(&pins, pinned).unwrap();
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=android-ndk"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("android-ndk 1.0.0: android-ndk-r2-linux.zip is NDK 2.0.0"),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.path("local/android-ndk").exists());
    assert!(!fixture.path("local/.staging/android-ndk").exists());
}

#[test]
fn the_ndk_is_a_noop_off_linux_x64_in_both_modes() {
    let fixture = Fixture::new();
    for host in ["linux-arm64", "osx-arm64", "win-x64"] {
        for check in ["-DACACIA_LOCAL_CHECK_ONLY=OFF", "-DACACIA_LOCAL_CHECK_ONLY=ON"] {
            let output = fixture.run(host, &["-DACACIA_LOCAL_TOOLS=android-ndk", check]);
            assert_success(&output);
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("Skip android-ndk: Linux x64 only"),
                "{host}"
            );
            assert!(!fixture.path("local/android-ndk").exists());
        }
    }
}
