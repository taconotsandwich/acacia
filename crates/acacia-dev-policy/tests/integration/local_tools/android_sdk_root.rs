//! The Android SDK root installs the pinned NDK under `ndk/<version>`, and
//! the platform and build-tools where sdkmanager would with the package.xml
//! it would write, beside the Android SDK License file the user accepted.

use super::*;

const PREBUILT: &str = "toolchains/llvm/prebuilt/linux-x86_64/bin";

/// The version folder the fixture's pins name.
const VERSION: &str = "android-1.2_build-tools-1.0.0_ndk-1.0.0";

/// An NDK zip under `android-ndk-r1`, the top folder its name gives, whose
/// `source.properties` names `revision` and whose `clang` links to the
/// versioned driver, as the release's does.
pub(super) fn pack_ndk(fixture: &Fixture, name: &str, revision: &str) {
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

/// A platform zip under `android-<api level>`, whose `source.properties`
/// names `level` and leaves the display version a template, as the
/// release's does.
pub(super) fn pack_platform(fixture: &Fixture, name: &str, level: &str) {
    let properties = format!("android-{level}/source.properties");
    let library = format!("android-{level}/android.jar");
    let contents = format!(
        "Pkg.Desc=Android SDK Platform ${{PLATFORM_VERSION}}\n\
         Pkg.Revision=2\n\
         AndroidVersion.ApiLevel={level}\n\
         AndroidVersion.ExtensionLevel=3\n\
         AndroidVersion.IsBaseSdk=true\n\
         Layoutlib.Api=4\n"
    );
    fixture.pack(
        name,
        &[(properties.as_str(), contents.as_str()), (library.as_str(), "android")],
        &[],
    );
}

/// A build-tools zip under `android-1.0`, a top folder its revision does not
/// give, whose `source.properties` names `revision`.
pub(super) fn pack_build_tools(fixture: &Fixture, name: &str, revision: &str) {
    let contents = format!("Pkg.Desc=Android SDK Build-Tools\nPkg.Revision={revision}\n");
    fixture.pack(
        name,
        &[
            ("android-1.0/source.properties", contents.as_str()),
            ("android-1.0/aapt2", "aapt2"),
        ],
        &[],
    );
}

/// The package.xml sdkmanager writes for a package, as the Fedora image does.
fn package_xml(path: &str, details: &str, revision: &str, display: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <ns2:repository xmlns:ns2=\"http://schemas.android.com/repository/android/common/02\" \
         xmlns:ns5=\"http://schemas.android.com/repository/android/generic/02\" \
         xmlns:ns8=\"http://schemas.android.com/sdk/android/repo/repository2/03\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n\
         <localPackage path=\"{path}\" obsolete=\"false\">{details}<revision>{revision}</revision>\
         <display-name>{display}</display-name></localPackage>\n\
         </ns2:repository>\n"
    )
}

/// Replaces the pin of the mirror's `name` with the digest of its current
/// bytes, as a pin of another release would read.
fn repin(fixture: &Fixture, pinned: &str, name: &str) {
    let pins = fixture.path("workspace/.config/dev-tools.toml");
    let current = fixture.digest("sha256", name);
    fs::write(&pins, fs::read_to_string(&pins).unwrap().replace(pinned, &current)).unwrap();
}

#[test]
fn the_sdk_root_installs_its_packages_with_the_license() {
    let fixture = Fixture::new();
    let host = "linux-x64";
    assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=android-sdk-root"]));
    let prefix = fixture.path("local/android-sdk-root").join(VERSION);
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
            "platforms/android-1.2/android.jar".to_owned(),
            "platforms/android-1.2/package.xml".to_owned(),
            "platforms/android-1.2/source.properties".to_owned(),
            "build-tools/1.0.0/aapt2".to_owned(),
            "build-tools/1.0.0/package.xml".to_owned(),
            "build-tools/1.0.0/source.properties".to_owned(),
        ])
    );
    assert_eq!(
        fs::read_to_string(prefix.join("platforms/android-1.2/package.xml")).unwrap(),
        package_xml(
            "platforms;android-1.2",
            "<type-details xsi:type=\"ns8:platformDetailsType\"><api-level>1.2</api-level>\
             <extension-level>3</extension-level><base-extension>true</base-extension>\
             <layoutlib api=\"4\"/></type-details>",
            "<major>2</major>",
            "Android SDK Platform 1.2",
        )
    );
    assert_eq!(
        fs::read_to_string(prefix.join("build-tools/1.0.0/package.xml")).unwrap(),
        package_xml(
            "build-tools;1.0.0",
            "<type-details xsi:type=\"ns5:genericDetailsType\"/>",
            "<major>1</major><minor>0</minor><micro>0</micro>",
            "Android SDK Build-Tools 1.0.0",
        )
    );
    assert_eq!(
        fs::read_to_string(prefix.join("licenses/android-sdk-license")).unwrap(),
        "\n24333f8a63b6825ea9c5514f83c2829b004d1fee"
    );
    assert_eq!(
        fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
        format!(
            "android-sdk-root {VERSION}\n{host}\n\
             android-ndk-r1-linux.zip SHA256={}\n\
             platform-1.2_r01.zip SHA256={}\n\
             build-tools_r1_linux.zip SHA256={}\n\
             license=24333f8a63b6825ea9c5514f83c2829b004d1fee\n",
            fixture.digest("sha256", "android-ndk-r1-linux.zip"),
            fixture.digest("sha256", "platform-1.2_r01.zip"),
            fixture.digest("sha256", "build-tools_r1_linux.zip"),
        )
    );
    assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
    let check = ["-DACACIA_LOCAL_TOOLS=android-sdk-root", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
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
        message(&stale).contains(&format!("android-sdk-root {VERSION}: missing or stale")),
        "{}",
        stderr(&stale)
    );
}

/// Runs the SDK root's install, which must refuse with `refusal` and leave
/// neither the root nor its staging behind.
fn assert_refused(fixture: &Fixture, refusal: &str) {
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=android-sdk-root"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        message(&output).contains(&format!("android-sdk-root {VERSION}: {refusal}")),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.path("local/android-sdk-root").exists());
    assert!(!fixture.path("local/.staging/android-sdk-root").exists());
}

#[test]
fn an_ndk_zip_of_another_revision_is_refused_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    pack_ndk(&fixture, "android-ndk-r2-linux.zip", "2.0.0");
    let pins = fixture.path("workspace/.config/dev-tools.toml");
    let pinned = fs::read_to_string(&pins)
        .unwrap()
        .replace("android-ndk-r1-linux.zip", "android-ndk-r2-linux.zip")
        .replace(
            &fixture.digest("sha256", "android-ndk-r1-linux.zip"),
            &fixture.digest("sha256", "android-ndk-r2-linux.zip"),
        );
    fs::write(&pins, pinned).unwrap();
    assert_refused(&fixture, "android-ndk-r2-linux.zip is NDK 2.0.0");
}

#[test]
fn a_platform_zip_of_another_api_level_is_refused_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    let pinned = fixture.digest("sha256", "platform-1.2_r01.zip");
    pack_platform(&fixture, "platform-1.2_r01.zip", "1.3");
    repin(&fixture, &pinned, "platform-1.2_r01.zip");
    assert_refused(&fixture, "platform-1.2_r01.zip is API level 1.3");
}

#[test]
fn a_build_tools_zip_of_another_revision_is_refused_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    let pinned = fixture.digest("sha256", "build-tools_r1_linux.zip");
    pack_build_tools(&fixture, "build-tools_r1_linux.zip", "1.0.1");
    repin(&fixture, &pinned, "build-tools_r1_linux.zip");
    assert_refused(&fixture, "build-tools_r1_linux.zip is build-tools 1.0.1");
}

#[test]
fn a_package_zip_with_two_top_folders_is_refused_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    let pinned = fixture.digest("sha256", "platform-1.2_r01.zip");
    fixture.pack(
        "platform-1.2_r01.zip",
        &[("android-1.2/android.jar", "android"), ("extra/README", "extra")],
        &[],
    );
    repin(&fixture, &pinned, "platform-1.2_r01.zip");
    assert_refused(&fixture, "platform-1.2_r01.zip holds more than one top folder");
}

#[test]
fn the_sdk_root_is_a_noop_off_linux_x64_in_both_modes() {
    let fixture = Fixture::new();
    for host in ["linux-arm64", "osx-arm64", "win-x64"] {
        for check in ["-DACACIA_LOCAL_CHECK_ONLY=OFF", "-DACACIA_LOCAL_CHECK_ONLY=ON"] {
            let output = fixture.run(host, &["-DACACIA_LOCAL_TOOLS=android-sdk-root", check]);
            assert_success(&output);
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("Skip android-sdk-root: Linux x64 only"),
                "{host}"
            );
            assert!(!fixture.path("local/android-sdk-root").exists());
        }
    }
}
