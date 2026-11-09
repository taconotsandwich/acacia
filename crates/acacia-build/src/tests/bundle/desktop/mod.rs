use super::*;
mod generated_payload;

fn write_bundle_manifest(project_dir: &Path, bundle_toml: &str) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!("{bundle_toml}\n[engine.packages]\nenabled = []\n"),
    )
    .unwrap();
}

fn fake_linked_executable(project_dir: &Path, target_dir: &str, name: &str) -> PathBuf {
    let linked = project_dir
        .join("builds")
        .join(target_dir)
        .join("dev/linked");
    std::fs::create_dir_all(&linked).unwrap();
    let executable = linked.join(name);
    std::fs::write(&executable, "fake executable").unwrap();
    executable
}

fn relative_tree(root: &Path) -> Vec<String> {
    fn collect(root: &Path, current: &Path, entries: &mut Vec<String>) {
        for entry in std::fs::read_dir(current).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            entries.push(
                path.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
            if entry.file_type().unwrap().is_dir() {
                collect(root, &path, entries);
            }
        }
    }

    let mut entries = Vec::new();
    collect(root, root, &mut entries);
    entries.sort();
    entries
}

fn default_info_plist(app_name: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.acacia.{id}</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>
</dict>
</plist>"#,
        name = app_name,
        id = app_name.to_lowercase(),
    )
}

#[test]
fn detects_macho_magics() {
    assert!(is_macho_magic([0xCF, 0xFA, 0xED, 0xFE]));
    assert!(is_macho_magic([0xCA, 0xFE, 0xBA, 0xBE]));
    assert!(!is_macho_magic([b'M', b'Z', 0x90, 0x00]));
}

fn read_entitlement_dictionary(path: &Path) -> plist::Dictionary {
    plist::Value::from_file(path)
        .unwrap()
        .as_dictionary()
        .unwrap()
        .clone()
}

#[test]
fn coreclr_generates_required_entitlements_without_project_declarations() {
    let merged = macos::merge_coreclr_entitlements(None).unwrap();
    let dictionary = read_entitlement_dictionary(merged.path());

    for key in acacia_scripting_build::macos::CORECLR_HARDENED_RUNTIME_ENTITLEMENTS {
        assert_eq!(dictionary.get(key), Some(&plist::Value::Boolean(true)));
    }
}

#[test]
fn coreclr_merges_project_entitlements_without_losing_them() {
    let temp = tempfile::tempdir().unwrap();
    let declared = temp.path().join("Alias.entitlements");
    std::fs::write(
        &declared,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>com.apple.security.device.camera</key>
    <true/>
</dict>
</plist>
"#,
    )
    .unwrap();

    let merged = macos::merge_coreclr_entitlements(Some(&declared)).unwrap();
    let dictionary = read_entitlement_dictionary(merged.path());

    assert_eq!(
        dictionary.get("com.apple.security.device.camera"),
        Some(&plist::Value::Boolean(true))
    );
    for key in acacia_scripting_build::macos::CORECLR_HARDENED_RUNTIME_ENTITLEMENTS {
        assert_eq!(dictionary.get(key), Some(&plist::Value::Boolean(true)));
    }
}

#[test]
fn coreclr_rejects_a_disabled_required_entitlement() {
    let temp = tempfile::tempdir().unwrap();
    let declared = temp.path().join("App.entitlements");
    std::fs::write(
        &declared,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>com.apple.security.cs.allow-jit</key>
    <false/>
</dict>
</plist>
"#,
    )
    .unwrap();

    let error = macos::merge_coreclr_entitlements(Some(&declared)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert_eq!(
        error.to_string(),
        "macOS entitlement 'com.apple.security.cs.allow-jit' is required by CoreCLR and cannot be false"
    );
}

#[test]
fn nativeaot_does_not_apply_coreclr_entitlement_requirements() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(
        temp.path().join("App.entitlements"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>com.apple.security.cs.allow-jit</key>
    <false/>
</dict>
</plist>
"#,
    )
    .unwrap();
    write_bundle_manifest(
        temp.path(),
        r#"
[bundle.macos]
entitlements = "App.entitlements"
"#,
    );
    let executable = fake_linked_executable(temp.path(), "aarch64-apple-darwin", "TestGame");

    bundle_macos(
        &temp.path().join("bundle"),
        "TestGame",
        &executable,
        Some(ManagedHostMode::NativeAot),
        None,
        None,
        &|| false,
    )
    .unwrap();
}

#[test]
fn declared_native_library_lands_in_macos_frameworks() {
    let temp = tempfile::tempdir().unwrap();
    let native_dir = temp.path().join("native");
    std::fs::create_dir_all(&native_dir).unwrap();
    std::fs::write(native_dir.join("libVision.dylib"), "swift dylib").unwrap();
    write_bundle_manifest(
        temp.path(),
        r#"
[[bundle.native_library]]
source = "native/libVision.dylib"
platforms = ["macos"]

[[bundle.native_library]]
source = "native/not-built-on-macos.dll"
platforms = ["windows"]
"#,
    );
    let executable = fake_linked_executable(temp.path(), "aarch64-apple-darwin", "TestGame");
    let output = temp.path().join("bundle");

    bundle_macos(&output, "TestGame", &executable, None, None, None, &|| {
        false
    })
    .unwrap();

    let frameworks = output.join("TestGame.app/Contents/Frameworks");
    assert_eq!(
        std::fs::read_to_string(frameworks.join("libVision.dylib")).unwrap(),
        "swift dylib"
    );
    assert!(!frameworks.join("not-built-on-macos.dll").exists());
}

#[test]
fn declared_resource_directory_tree_lands_in_macos_resources_intact() {
    let temp = tempfile::tempdir().unwrap();
    let model = temp.path().join("native/Models/face.mlmodelc");
    std::fs::create_dir_all(model.join("analytics")).unwrap();
    std::fs::create_dir_all(model.join("weights/chunks")).unwrap();
    std::fs::write(model.join("analytics/coremldata.bin"), "metadata").unwrap();
    std::fs::write(model.join("weights/chunks/weight.bin"), "weights").unwrap();
    write_bundle_manifest(
        temp.path(),
        r#"
[[bundle.resource]]
source = "native/Models/face.mlmodelc"
destination = "Models/yolo/face.mlmodelc"
"#,
    );
    let executable = fake_linked_executable(temp.path(), "aarch64-apple-darwin", "TestGame");
    let output = temp.path().join("bundle");

    bundle_macos(&output, "TestGame", &executable, None, None, None, &|| {
        false
    })
    .unwrap();

    let staged = output.join("TestGame.app/Contents/Resources/Models/yolo/face.mlmodelc");
    assert!(staged.is_dir());
    assert_eq!(
        std::fs::read_to_string(staged.join("analytics/coremldata.bin")).unwrap(),
        "metadata"
    );
    assert_eq!(
        std::fs::read_to_string(staged.join("weights/chunks/weight.bin")).unwrap(),
        "weights"
    );
}

#[test]
fn declared_info_plist_keys_merge_without_clobbering_required_keys() {
    let temp = tempfile::tempdir().unwrap();
    write_bundle_manifest(
        temp.path(),
        r#"
[bundle.macos.info_plist]
NSCameraUsageDescription = "Camera access is required."
LSUIElement = true
CFBundleExecutable = "WrongExecutable"
"#,
    );
    let executable = fake_linked_executable(temp.path(), "aarch64-apple-darwin", "TestGame");
    let output = temp.path().join("bundle");

    bundle_macos(&output, "TestGame", &executable, None, None, None, &|| {
        false
    })
    .unwrap();

    let plist = std::fs::read_to_string(output.join("TestGame.app/Contents/Info.plist")).unwrap();
    assert!(plist.contains(
        "<key>NSCameraUsageDescription</key>\n    <string>Camera access is required.</string>"
    ));
    assert!(plist.contains("<key>LSUIElement</key>\n    <true/>"));
    assert_eq!(plist.matches("<key>CFBundleExecutable</key>").count(), 1);
    assert!(plist.contains("<key>CFBundleExecutable</key>\n    <string>TestGame</string>"));
    assert!(!plist.contains("WrongExecutable"));
}

#[test]
fn missing_declared_native_library_names_its_source() {
    let temp = tempfile::tempdir().unwrap();
    write_bundle_manifest(
        temp.path(),
        r#"
[[bundle.native_library]]
source = "native/typo/libMissing.dylib"
platforms = ["macos"]
"#,
    );
    let executable = fake_linked_executable(temp.path(), "aarch64-apple-darwin", "TestGame");
    let output = temp.path().join("bundle");

    let error = bundle_macos(&output, "TestGame", &executable, None, None, None, &|| {
        false
    })
    .unwrap_err();

    let crate::BuildError::Io(error) = error else {
        panic!("expected file failure");
    };
    assert_eq!(error.kind(), ErrorKind::NotFound);
    assert_eq!(
        error.to_string(),
        "bundle native library source does not exist: 'native/typo/libMissing.dylib'"
    );
    assert!(!output.join("TestGame.app").exists());
}

#[test]
fn zero_declarations_preserve_existing_desktop_bundle_layouts() {
    let temp = tempfile::tempdir().unwrap();
    write_bundle_manifest(temp.path(), "");
    let executable = fake_linked_executable(temp.path(), "aarch64-apple-darwin", "TestGame");

    let macos_output = temp.path().join("macos-bundle");
    bundle_macos(
        &macos_output,
        "TestGame",
        &executable,
        None,
        None,
        None,
        &|| false,
    )
    .unwrap();
    let app = macos_output.join("TestGame.app");
    assert_eq!(
        relative_tree(&app),
        [
            "Contents",
            "Contents/Info.plist",
            "Contents/MacOS",
            "Contents/MacOS/TestGame",
            "Contents/Resources",
        ]
    );
    assert_eq!(
        std::fs::read_to_string(app.join("Contents/Info.plist")).unwrap(),
        default_info_plist("TestGame")
    );

    let windows_output = temp.path().join("windows-bundle");
    bundle_windows(&windows_output, "TestGame", &executable, None, &|| false).unwrap();
    assert_eq!(
        relative_tree(&windows_output.join("TestGame")),
        ["TestGame.exe"]
    );

    let linux_output = temp.path().join("linux-bundle");
    bundle_linux(&linux_output, "TestGame", &executable, None).unwrap();
    assert_eq!(
        relative_tree(&linux_output.join("TestGame")),
        ["TestGame", "launch.sh"]
    );
}

#[cfg(unix)]
#[test]
fn linux_launcher_preserves_project_arguments_and_exit_status() {
    let temp = tempfile::tempdir().unwrap();
    write_bundle_manifest(temp.path(), "");
    let name = "Editor's app";
    let executable = fake_linked_executable(temp.path(), "x86_64-unknown-linux-gnu", name);
    std::fs::write(&executable, "#!/bin/sh\nprintf '%s\\0' \"$@\"\nexit 27\n").unwrap();
    let output = temp.path().join("bundle with spaces");
    bundle_linux(&output, name, &executable, None).unwrap();
    let arguments = ["/projects/my project", "", "--", "literal '$HOME' `value`"];
    let result = std::process::Command::new(output.join(name).join("launch.sh"))
        .args(arguments)
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(27));
    assert_eq!(
        result.stdout,
        format!("{}\0", arguments.join("\0")).as_bytes()
    );
}

#[test]
fn windows_and_linux_stage_platform_libraries_and_resources_next_to_executable() {
    let temp = tempfile::tempdir().unwrap();
    let native = temp.path().join("native");
    std::fs::create_dir_all(native.join("config")).unwrap();
    for library in [
        "libAll.bin",
        "WindowsOnly.dll",
        "libLinuxOnly.so",
        "libUbuntuOnly.so",
    ] {
        std::fs::write(native.join(library), library).unwrap();
    }
    std::fs::write(native.join("config/runtime.json"), "configuration").unwrap();
    write_bundle_manifest(
        temp.path(),
        r#"
[[bundle.native_library]]
source = "native/libAll.bin"

[[bundle.native_library]]
source = "native/WindowsOnly.dll"
platforms = ["windows"]

[[bundle.native_library]]
source = "native/libLinuxOnly.so"
platforms = ["linux"]

[[bundle.native_library]]
source = "native/libUbuntuOnly.so"
platforms = ["ubuntu"]

[[bundle.resource]]
source = "native/config/runtime.json"
destination = "Config/runtime.json"
"#,
    );

    let windows_executable =
        fake_linked_executable(temp.path(), "x86_64-pc-windows-msvc", "TestGame.exe");
    let windows_output = temp.path().join("windows-bundle");
    bundle_windows(
        &windows_output,
        "TestGame",
        &windows_executable,
        None,
        &|| false,
    )
    .unwrap();
    let windows = windows_output.join("TestGame");
    assert!(windows.join("libAll.bin").exists());
    assert!(windows.join("WindowsOnly.dll").exists());
    assert!(!windows.join("libLinuxOnly.so").exists());
    assert!(!windows.join("libUbuntuOnly.so").exists());
    assert_eq!(
        std::fs::read_to_string(windows.join("Config/runtime.json")).unwrap(),
        "configuration"
    );

    let linux_executable = fake_linked_executable(temp.path(), "ubuntu", "TestGame");
    let linux_output = temp.path().join("linux-bundle");
    bundle_linux(&linux_output, "TestGame", &linux_executable, None).unwrap();
    let linux = linux_output.join("TestGame");
    assert!(linux.join("libAll.bin").exists());
    assert!(!linux.join("WindowsOnly.dll").exists());
    assert!(linux.join("libLinuxOnly.so").exists());
    assert!(linux.join("libUbuntuOnly.so").exists());
    assert_eq!(
        std::fs::read_to_string(linux.join("Config/runtime.json")).unwrap(),
        "configuration"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn macos_bundle_is_valid_after_resources_are_staged() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("main.c");
    let executable = temp.path().join("test-game");
    let library_source = temp.path().join("nested.c");
    let library = temp.path().join("native/libNested.dylib");
    std::fs::write(&source, "int main(void) { return 0; }\n").unwrap();
    std::fs::write(&library_source, "int nested(void) { return 1; }\n").unwrap();
    std::fs::create_dir_all(library.parent().unwrap()).unwrap();
    let status = std::process::Command::new("cc")
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .status()
        .unwrap();
    assert!(status.success());
    let status = std::process::Command::new("cc")
        .args(["-dynamiclib", "-o"])
        .arg(&library)
        .arg(&library_source)
        .status()
        .unwrap();
    assert!(status.success());

    std::fs::write(
        temp.path().join("App.entitlements"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>com.apple.security.cs.disable-library-validation</key>
    <true/>
</dict>
</plist>
"#,
    )
    .unwrap();
    write_bundle_manifest(
        temp.path(),
        r#"
[[bundle.native_library]]
source = "native/libNested.dylib"
platforms = ["macos"]

[bundle.macos]
entitlements = "App.entitlements"
"#,
    );

    let linked = temp.path().join("builds/aarch64-apple-darwin/dev/linked");
    std::fs::create_dir_all(linked.join("data")).unwrap();
    std::fs::copy(&executable, linked.join("TestGame")).unwrap();
    std::fs::write(linked.join("data/catalog.bin"), "catalog").unwrap();

    let output = temp.path().join("bundle");
    bundle_macos(
        &output,
        "TestGame",
        &linked.join("TestGame"),
        Some(ManagedHostMode::CoreClr),
        None,
        None,
        &|| false,
    )
    .unwrap();
    let app = output.join("TestGame.app");
    let verify = std::process::Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app)
        .output()
        .unwrap();
    println!(
        "codesign --verify --deep --strict stdout:\n{}",
        String::from_utf8_lossy(&verify.stdout)
    );
    println!(
        "codesign --verify --deep --strict stderr:\n{}",
        String::from_utf8_lossy(&verify.stderr)
    );
    assert!(
        verify.status.success(),
        "codesign verification failed: {}",
        String::from_utf8_lossy(&verify.stderr)
    );

    let display = std::process::Command::new("codesign")
        .args(["--display", "--entitlements", "-"])
        .arg(app.join("Contents/MacOS/TestGame"))
        .output()
        .unwrap();
    assert!(display.status.success());
    let entitlements = String::from_utf8_lossy(&display.stdout);
    assert!(entitlements.contains("com.apple.security.cs.allow-jit"));
    assert!(entitlements.contains("com.apple.security.cs.allow-unsigned-executable-memory"));
    assert!(entitlements.contains("com.apple.security.cs.disable-library-validation"));
}
#[cfg(target_os = "macos")]
mod signing_control;
