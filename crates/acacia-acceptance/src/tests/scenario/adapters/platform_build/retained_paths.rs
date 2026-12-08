use super::*;

#[test]
fn android_child_rejects_a_mutated_retained_target_wrapper() {
    let fixture = TestRoot::new("mutated-android-wrapper");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::AndroidArm64, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::AndroidArm64,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    let wrapper = root.join(
        "sdk/ndk/26.1/toolchains/llvm/prebuilt/host/bin/\
         aarch64-linux-android26-clang.cmd",
    );
    fs::write(wrapper, b"mutated target wrapper").unwrap();

    let error = adapter.configure_child(&mut Command::new("worker")).unwrap_err();

    assert!(
        error.contains("Android C target wrapper identity changed after capability probe"),
        "{error}"
    );
}

#[test]
fn android_child_rejects_a_same_bytes_replacement_of_the_retained_archiver() {
    let fixture = TestRoot::new("replaced-android-archiver");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::AndroidArm64, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::AndroidArm64,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    let archiver = root.join("sdk/ndk/26.1/toolchains/llvm/prebuilt/host/bin/llvm-ar.exe");
    let retained_bytes = fs::read(&archiver).unwrap();
    fs::rename(&archiver, archiver.with_extension("retained")).unwrap();
    executable(&archiver);
    assert_eq!(fs::read(&archiver).unwrap(), retained_bytes);

    let error = adapter.configure_child(&mut Command::new("worker")).unwrap_err();

    assert!(
        error.contains("Android archiver identity changed after capability probe"),
        "{error}"
    );
}

#[test]
fn android_child_uses_retained_paths_when_shadow_names_appear_after_probe() {
    let fixture = TestRoot::new("shadow-android-tools");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::AndroidArm64, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::AndroidArm64,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    let ndk_bin = root.join("sdk/ndk/26.1/toolchains/llvm/prebuilt/host/bin");
    for path in [
        ndk_bin.join("aarch64-linux-android26-clang"),
        ndk_bin.join("aarch64-linux-android26-clang++"),
        ndk_bin.join("llvm-ar"),
    ] {
        executable(&path);
    }
    let mut command = Command::new("worker");

    adapter.configure_child(&mut command).unwrap();

    let environment = command_environment(&command);
    for (name, retained) in [
        (
            "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER",
            ndk_bin.join("aarch64-linux-android26-clang.cmd"),
        ),
        (
            "CC_aarch64_linux_android",
            ndk_bin.join("aarch64-linux-android26-clang.cmd"),
        ),
        (
            "CXX_aarch64_linux_android",
            ndk_bin.join("aarch64-linux-android26-clang++.cmd"),
        ),
        ("AR_aarch64_linux_android", ndk_bin.join("llvm-ar.exe")),
    ] {
        assert_eq!(
            environment.get(OsStr::new(name)).and_then(|value| value.as_deref()),
            Some(retained.as_os_str()),
            "{name} did not retain its probed executable path"
        );
    }
}

#[test]
fn canonical_windows_root_validates_absolute_canonical_directory() {
    let fixture = TestRoot::new("canonical-windows-root");
    let root = fixture.path();
    let file = root.join("not-a-dir.txt");
    fs::write(&file, b"content").unwrap();

    assert!(
        super::environment::canonical_windows_root("windows-root", PathBuf::from("relative/path"))
            .unwrap_err()
            .contains("is not absolute")
    );
    assert!(
        super::environment::canonical_windows_root("windows-root", file)
            .unwrap_err()
            .contains("is not a directory")
    );
    assert_eq!(
        super::environment::canonical_windows_root("windows-root", root.to_path_buf()).unwrap(),
        root.canonicalize().unwrap()
    );
}
