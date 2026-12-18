use super::*;
use acacia_project::native_build::{bundle_with_native_build_outputs, native_step_output_dir};
use acacia_project::platform::{ANDROID_MIN_OS_VERSION, IOS_MIN_OS_VERSION, MACOS_MIN_OS_VERSION};

fn write_project_manifest(project_dir: &Path, extra: &str) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"[project]
name = "native-step-game"
version = "0.1.0"

[engine.packages]
enabled = []

{extra}
"#
        ),
    )
    .unwrap();
}

#[test]
fn native_build_steps_run_before_csharp_compile_and_record_stage_order() {
    let project = tempfile::tempdir().unwrap();
    let target = TargetPlatform::detect_host();
    let token = target.package_token();
    write_project_manifest(
        project.path(),
        &format!(
            r#"[build.native.prep]
run = ["/bin/sh", "-c", "printf 'prepared' > \"$ACACIA_OUT/libprep.dylib\""]
targets = ["{token}"]

[build.native.prep.outputs]
{token} = ["libprep.dylib"]
"#
        ),
    );

    let ctx = BuildContext::new(project.path(), BuildProfile::Dev, target, RuntimeRole::Client, None).unwrap();
    let mut output = Vec::new();
    let mut progress = BuildProgress::new(&mut output, 2);
    let managed = run_native_steps_then_compile_scripts(&mut progress, &ctx).unwrap();
    assert!(managed.host_mode.is_none());

    let stage_ids: Vec<String> = progress.into_stages().into_iter().map(|stage| stage.stage).collect();
    assert_eq!(stage_ids, vec!["run_native_build_steps", "compile_scripts"]);

    let expected = native_step_output_dir(&ctx.project_dir, "prep", token, "dev").join("libprep.dylib");
    assert_eq!(std::fs::read_to_string(expected).unwrap(), "prepared");
}

#[test]
fn failing_native_build_step_stops_before_csharp_compile() {
    let project = tempfile::tempdir().unwrap();
    let target = TargetPlatform::detect_host();
    let token = target.package_token();
    let csharp_dir = project.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&csharp_dir).unwrap();
    std::fs::write(csharp_dir.join("Game.csproj"), "<Project></Project>").unwrap();
    write_project_manifest(
        project.path(),
        &format!(
            r#"[build.native.broken]
run = ["/bin/sh", "-c", "echo native-fail >&2; exit 3"]
targets = ["{token}"]

[build.native.broken.outputs]
{token} = ["libbroken.dylib"]
"#
        ),
    );

    let ctx = BuildContext::new(project.path(), BuildProfile::Dev, target, RuntimeRole::Client, None).unwrap();
    let mut output = Vec::new();
    let mut progress = BuildProgress::new(&mut output, 2);
    let error = run_native_steps_then_compile_scripts(&mut progress, &ctx)
        .err()
        .expect("failing native step must fail before C# compile");
    assert!(
        matches!(
            error,
            BuildError::NativeBuild(ref inner)
                if matches!(
                    inner.as_ref(),
                    acacia_project::native_build::NativeBuildError::StepNonZeroExit {
                        step,
                        target: err_target,
                        detail,
                        ..
                    } if step == "broken" && err_target == token && detail.contains("native-fail")
                )
        ),
        "unexpected error: {error:?}"
    );

    let stage_ids: Vec<String> = progress.into_stages().into_iter().map(|stage| stage.stage).collect();
    assert_eq!(stage_ids, vec!["run_native_build_steps"]);
}

#[test]
fn build_stages_native_step_outputs_for_macos_ios_and_android() {
    let project = tempfile::tempdir().unwrap();
    write_project_manifest(
        project.path(),
        r#"[build.native.vision]
run = ["/bin/sh", "-c", "printf 'lib-data' > \"$ACACIA_OUT/$1\"", "step", "libVision.dylib"]
targets = ["macos"]

[build.native.vision.outputs]
macos = ["libVision.dylib"]

[build.native.mobile_ios]
run = ["/bin/sh", "-c", "printf 'ios-archive' > \"$ACACIA_OUT/libVision.a\""]
targets = ["ios"]

[build.native.mobile_ios.outputs]
ios = ["libVision.a"]

[build.native.mobile_android]
run = ["/bin/sh", "-c", "printf 'android-so' > \"$ACACIA_OUT/libVision.so\""]
targets = ["android"]

[build.native.mobile_android.outputs]
android = ["libVision.so"]
"#,
    );

    // macOS staging into Contents/Frameworks (and Mach-O signing path).
    let macos_ctx = BuildContext::new(
        project.path(),
        BuildProfile::Release,
        TargetPlatform::MacOS,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    if cfg!(target_os = "macos") {
        step_run_native_build_steps(&macos_ctx).unwrap();
    } else {
        let out = native_step_output_dir(&macos_ctx.project_dir, "vision", "macos", "release");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("libVision.dylib"), "lib-data").unwrap();
    }
    let macos_bundle_out = project.path().join("bundle-macos");
    let macos_paths = macos_ctx.paths.clone().with_bundle_dir(macos_bundle_out.clone());
    let exe_macos = macos_paths.linked_executable().unwrap();
    std::fs::create_dir_all(exe_macos.parent().unwrap()).unwrap();
    std::fs::write(&exe_macos, "fake executable").unwrap();
    crate::bundle::bundle_macos(&macos_paths, &macos_ctx.manifest, None, None, None, &|| false).unwrap();
    assert_eq!(
        std::fs::read_to_string(macos_bundle_out.join(format!(
            "{}.app/Contents/Frameworks/libVision.dylib",
            macos_paths.product_name()
        )))
        .unwrap(),
        "lib-data"
    );

    // iOS staging into Libraries/ with -force_load in project.pbxproj.
    let ios_out = native_step_output_dir(&macos_ctx.project_dir, "mobile_ios", "ios", "dev");
    std::fs::create_dir_all(&ios_out).unwrap();
    std::fs::write(ios_out.join("libVision.a"), "ios-archive").unwrap();
    let ios_bundle = bundle_with_native_build_outputs(
        &macos_ctx.manifest.bundle,
        &macos_ctx.manifest.build.native,
        "ios",
        "dev",
    );
    let linked_ios = project.path().join("linked-ios");
    std::fs::create_dir_all(&linked_ios).unwrap();
    std::fs::write(linked_ios.join("libacacia_runtime.a"), "runtime-a").unwrap();
    let ios_bundle_out = project.path().join("bundle-ios");
    crate::bundle::bundle_ios(
        &ios_bundle_out,
        "TestGame",
        &linked_ios,
        &macos_ctx.project_dir,
        &ios_bundle,
        TargetPlatform::Ios,
        false,
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(ios_bundle_out.join("TestGame-ios/Libraries/libVision.a")).unwrap(),
        "ios-archive"
    );
    let pbxproj =
        std::fs::read_to_string(ios_bundle_out.join("TestGame-ios/TestGame.xcodeproj/project.pbxproj")).unwrap();
    let lines: Vec<&str> = pbxproj.lines().map(str::trim).collect();
    assert!(
        lines
            .windows(2)
            .any(|pair| pair == ["\"-force_load\",", "\"$(PROJECT_DIR)/Libraries/libVision.a\","]),
        "expected -force_load for native step archive in pbxproj"
    );

    // Android staging into app/src/main/jniLibs/arm64-v8a/.
    let android_out = native_step_output_dir(&macos_ctx.project_dir, "mobile_android", "android", "dev");
    std::fs::create_dir_all(&android_out).unwrap();
    std::fs::write(android_out.join("libVision.so"), "android-so").unwrap();
    let android_bundle = bundle_with_native_build_outputs(
        &macos_ctx.manifest.bundle,
        &macos_ctx.manifest.build.native,
        "android",
        "dev",
    );
    let linked_android = project.path().join("linked-android");
    std::fs::create_dir_all(&linked_android).unwrap();
    std::fs::write(linked_android.join("libacacia_runtime.so"), "runtime-so").unwrap();
    let android_bundle_out = project.path().join("bundle-android");
    crate::bundle::bundle_android(
        &android_bundle_out,
        "TestGame",
        &linked_android,
        &macos_ctx.project_dir,
        &android_bundle,
        false,
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(
            android_bundle_out.join("TestGame-android/app/src/main/jniLibs/arm64-v8a/libVision.so")
        )
        .unwrap(),
        "android-so"
    );
}

#[test]
fn android_ndk_toolchain_resolver_populates_cc_cxx_ar_and_ndk_root() {
    let ndk = tempfile::tempdir().unwrap();
    let bin = ndk.path().join("toolchains/llvm/prebuilt/darwin-x86_64/bin");
    std::fs::create_dir_all(&bin).unwrap();
    for tool in [
        "aarch64-linux-android26-clang",
        "aarch64-linux-android26-clang++",
        "llvm-ar",
    ] {
        std::fs::write(bin.join(tool), "#!/bin/sh\n").unwrap();
    }

    let resolved = runtime_toolchain::resolve_android_native_toolchain_from_ndk(ndk.path().to_path_buf()).unwrap();
    assert_eq!(resolved.ndk_root, ndk.path());
    assert_eq!(resolved.cc, bin.join("aarch64-linux-android26-clang"));
    assert_eq!(resolved.cxx, bin.join("aarch64-linux-android26-clang++"));
    assert_eq!(resolved.ar, bin.join("llvm-ar"));
    assert_eq!(
        acacia_project::platform::default_min_os_version("macos"),
        Some(MACOS_MIN_OS_VERSION)
    );
    assert_eq!(
        acacia_project::platform::default_min_os_version("ios"),
        Some(IOS_MIN_OS_VERSION)
    );
    assert_eq!(
        acacia_project::platform::default_min_os_version("android"),
        Some(ANDROID_MIN_OS_VERSION)
    );
}
