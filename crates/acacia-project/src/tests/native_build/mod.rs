use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::bundle_staging::stage_editor_play_native_payload;
use crate::manifest::{BundleNativeLibrary, BundleSection, NativeBuildStep};
use crate::platform::{ANDROID_MIN_OS_VERSION, MACOS_MIN_OS_VERSION};

use super::*;

#[cfg(unix)]
fn sh_step(script: &str, targets: &[&str], outputs: &[(&str, &[&str])]) -> NativeBuildStep {
    NativeBuildStep {
        run: vec!["/bin/sh".to_string(), "-c".to_string(), script.to_string()],
        targets: targets.iter().map(|t| (*t).to_string()).collect(),
        outputs: outputs
            .iter()
            .map(|(target, files)| {
                (
                    (*target).to_string(),
                    files.iter().map(|file| (*file).to_string()).collect(),
                )
            })
            .collect(),
    }
}

#[cfg(unix)]
#[test]
fn runs_directly_without_shell_parsing_and_sets_apple_environment() {
    let project = tempfile::tempdir().unwrap();
    let script = r#"
printf 'ACACIA_TARGET=%s\n' "$ACACIA_TARGET" > "$ACACIA_OUT/env.txt"
printf 'ACACIA_PROFILE=%s\n' "$ACACIA_PROFILE" >> "$ACACIA_OUT/env.txt"
printf 'ACACIA_OUT=%s\n' "$ACACIA_OUT" >> "$ACACIA_OUT/env.txt"
printf 'ACACIA_PROJECT=%s\n' "$ACACIA_PROJECT" >> "$ACACIA_OUT/env.txt"
printf 'ACACIA_TARGET_TRIPLE=%s\n' "$ACACIA_TARGET_TRIPLE" >> "$ACACIA_OUT/env.txt"
printf 'ACACIA_ARCH=%s\n' "$ACACIA_ARCH" >> "$ACACIA_OUT/env.txt"
printf 'ACACIA_MIN_OS_VERSION=%s\n' "$ACACIA_MIN_OS_VERSION" >> "$ACACIA_OUT/env.txt"
printf 'ACACIA_APPLE_SDK=%s\n' "$ACACIA_APPLE_SDK" >> "$ACACIA_OUT/env.txt"
printf 'ARG1=%s\n' "$1" >> "$ACACIA_OUT/env.txt"
printf 'lib-bytes' > "$ACACIA_OUT/libvision.dylib"
"#;
    let mut steps = BTreeMap::new();
    steps.insert(
        "vision".to_string(),
        NativeBuildStep {
            run: vec![
                "/bin/sh".to_string(),
                "-c".to_string(),
                script.to_string(),
                "fixture-arg0".to_string(),
                "$HOME; echo nope".to_string(),
            ],
            targets: vec!["macos".to_string()],
            outputs: BTreeMap::from([("macos".to_string(), vec!["libvision.dylib".to_string()])]),
        },
    );

    let context = NativeBuildContext {
        target: "macos".to_string(),
        profile: "release".to_string(),
        target_triple: "aarch64-apple-darwin".to_string(),
        architecture: "aarch64".to_string(),
        min_os_version: Some(MACOS_MIN_OS_VERSION.to_string()),
        apple_sdk: Some(PathBuf::from("/Fake/MacOSX.sdk")),
        android_toolchain: None,
    };

    let produced = run_native_build_steps(project.path(), &steps, &context, None, &|| false).unwrap();
    let canonical_project = std::fs::canonicalize(project.path()).unwrap();
    let expected_out = native_step_output_dir(&canonical_project, "vision", "macos", "release");
    assert_eq!(produced, vec![expected_out.join("libvision.dylib")]);

    let dumped = std::fs::read_to_string(expected_out.join("env.txt")).unwrap();
    assert!(dumped.contains("ACACIA_TARGET=macos\n"), "{dumped}");
    assert!(dumped.contains("ACACIA_PROFILE=release\n"), "{dumped}");
    assert!(
        dumped.contains(&format!("ACACIA_OUT={}\n", expected_out.display())),
        "{dumped}"
    );
    assert!(
        dumped.contains(&format!("ACACIA_PROJECT={}\n", canonical_project.display())),
        "{dumped}"
    );
    assert!(
        dumped.contains("ACACIA_TARGET_TRIPLE=aarch64-apple-darwin\n"),
        "{dumped}"
    );
    assert!(dumped.contains("ACACIA_ARCH=aarch64\n"), "{dumped}");
    assert!(dumped.contains("ACACIA_MIN_OS_VERSION=13.0\n"), "{dumped}");
    assert!(dumped.contains("ACACIA_APPLE_SDK=/Fake/MacOSX.sdk\n"), "{dumped}");
    assert!(dumped.contains("ARG1=$HOME; echo nope\n"), "{dumped}");
}

#[cfg(unix)]
#[test]
fn android_step_receives_ndk_and_compiler_environment() {
    let project = tempfile::tempdir().unwrap();
    let script = r#"
{
  printf 'CC=%s\nCXX=%s\nAR=%s\n' "$CC" "$CXX" "$AR"
  printf 'ANDROID_NDK_HOME=%s\nACACIA_ANDROID_NDK=%s\n' "$ANDROID_NDK_HOME" "$ACACIA_ANDROID_NDK"
  printf 'ACACIA_MIN_OS_VERSION=%s\nACACIA_APPLE_SDK=%s\n' "$ACACIA_MIN_OS_VERSION" "${ACACIA_APPLE_SDK:-UNSET}"
} > "$ACACIA_OUT/libhelper.so"
"#;
    let mut steps = BTreeMap::new();
    steps.insert(
        "android_helper".to_string(),
        sh_step(script, &["android"], &[("android", &["libhelper.so"])]),
    );

    let context = NativeBuildContext {
        target: "android".to_string(),
        profile: "dev".to_string(),
        target_triple: "aarch64-linux-android".to_string(),
        architecture: "aarch64".to_string(),
        min_os_version: Some(ANDROID_MIN_OS_VERSION.to_string()),
        apple_sdk: None,
        android_toolchain: Some(AndroidNativeToolchain {
            ndk_root: PathBuf::from("/fake/ndk/27.0"),
            cc: PathBuf::from("/fake/ndk/27.0/bin/aarch64-linux-android26-clang"),
            cxx: PathBuf::from("/fake/ndk/27.0/bin/aarch64-linux-android26-clang++"),
            ar: PathBuf::from("/fake/ndk/27.0/bin/llvm-ar"),
        }),
    };

    let produced = run_native_build_steps(project.path(), &steps, &context, None, &|| false).unwrap();
    let dumped = std::fs::read_to_string(&produced[0]).unwrap();
    assert!(
        dumped.contains("CC=/fake/ndk/27.0/bin/aarch64-linux-android26-clang\n"),
        "{dumped}"
    );
    assert!(
        dumped.contains("CXX=/fake/ndk/27.0/bin/aarch64-linux-android26-clang++\n"),
        "{dumped}"
    );
    assert!(dumped.contains("AR=/fake/ndk/27.0/bin/llvm-ar\n"), "{dumped}");
    assert!(dumped.contains("ANDROID_NDK_HOME=/fake/ndk/27.0\n"), "{dumped}");
    assert!(dumped.contains("ACACIA_ANDROID_NDK=/fake/ndk/27.0\n"), "{dumped}");
    assert!(dumped.contains("ACACIA_MIN_OS_VERSION=26\n"), "{dumped}");
    assert!(dumped.contains("ACACIA_APPLE_SDK=UNSET\n"), "{dumped}");
}

#[cfg(unix)]
#[test]
fn nonzero_exit_fails_with_step_id_and_target() {
    let project = tempfile::tempdir().unwrap();
    let mut steps = BTreeMap::new();
    steps.insert(
        "bad_step".to_string(),
        sh_step("echo boom >&2; exit 7", &["macos"], &[("macos", &["libbad.dylib"])]),
    );
    let context = NativeBuildContext {
        target: "macos".to_string(),
        profile: "dev".to_string(),
        target_triple: "aarch64-apple-darwin".to_string(),
        architecture: "aarch64".to_string(),
        min_os_version: Some(MACOS_MIN_OS_VERSION.to_string()),
        apple_sdk: None,
        android_toolchain: None,
    };

    let error = run_native_build_steps(project.path(), &steps, &context, None, &|| false).unwrap_err();
    assert!(
        matches!(
            error,
            NativeBuildError::StepNonZeroExit {
                ref step,
                ref target,
                status,
                ref detail,
            } if step == "bad_step" && target == "macos" && status.code() == Some(7) && detail.contains("boom")
        ),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn missing_output_fails_with_step_id_target_and_output_path() {
    let project = tempfile::tempdir().unwrap();
    let mut steps = BTreeMap::new();
    steps.insert(
        "silent_step".to_string(),
        sh_step("true", &["linux"], &[("linux", &["sub/libmissing.so"])]),
    );
    let context = NativeBuildContext {
        target: "linux".to_string(),
        profile: "dev".to_string(),
        target_triple: "x86_64-unknown-linux-gnu".to_string(),
        architecture: "x86_64".to_string(),
        min_os_version: None,
        apple_sdk: None,
        android_toolchain: None,
    };

    let error = run_native_build_steps(project.path(), &steps, &context, None, &|| false).unwrap_err();
    assert!(
        matches!(
            error,
            NativeBuildError::MissingOutput {
                ref step,
                ref target,
                ref output,
                ..
            } if step == "silent_step" && target == "linux" && output == "sub/libmissing.so"
        ),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn skips_steps_for_other_targets_and_stages_outputs_into_play_payload() {
    let project = tempfile::tempdir().unwrap();
    let mut steps = BTreeMap::new();
    steps.insert(
        "macos_only".to_string(),
        sh_step(
            "printf 'native-payload' > \"$ACACIA_OUT/libvision.dylib\"",
            &["macos"],
            &[("macos", &["libvision.dylib"])],
        ),
    );
    steps.insert(
        "windows_only".to_string(),
        sh_step("exit 99", &["windows"], &[("windows", &["vision.dll"])]),
    );

    let context = NativeBuildContext {
        target: "macos".to_string(),
        profile: "dev".to_string(),
        target_triple: "aarch64-apple-darwin".to_string(),
        architecture: "aarch64".to_string(),
        min_os_version: Some(MACOS_MIN_OS_VERSION.to_string()),
        apple_sdk: None,
        android_toolchain: None,
    };

    run_native_build_steps(project.path(), &steps, &context, None, &|| false).unwrap();

    let effective = bundle_with_native_build_outputs(&BundleSection::default(), &steps, "macos", "dev");
    let payload_dir = project.path().join("play-payload");
    stage_editor_play_native_payload(project.path(), &effective, "macos", &payload_dir).unwrap();
    assert_eq!(
        std::fs::read_to_string(payload_dir.join("libvision.dylib")).unwrap(),
        "native-payload"
    );

    // Collision with an existing [bundle.native_library] of the same filename is rejected.
    std::fs::write(project.path().join("libvision.dylib"), "manual").unwrap();
    let colliding = BundleSection {
        native_libraries: vec![BundleNativeLibrary {
            source: "libvision.dylib".to_string(),
            platforms: vec!["macos".to_string()],
        }],
        ..BundleSection::default()
    };
    let effective_colliding = bundle_with_native_build_outputs(&colliding, &steps, "macos", "dev");
    let error = stage_editor_play_native_payload(project.path(), &effective_colliding, "macos", &payload_dir)
        .unwrap_err()
        .to_string();
    assert!(error.contains("conflicts"), "{error}");
}

#[cfg(target_os = "macos")]
#[test]
fn host_dev_resolves_apple_sdk_on_macos() {
    let context = NativeBuildContext::host_dev().unwrap();
    assert_eq!(context.target, "macos");
    assert_eq!(context.profile, "dev");
    assert_eq!(context.min_os_version.as_deref(), Some(MACOS_MIN_OS_VERSION));
    assert!(context.apple_sdk.as_ref().is_some_and(|path| path.is_dir()));
}
