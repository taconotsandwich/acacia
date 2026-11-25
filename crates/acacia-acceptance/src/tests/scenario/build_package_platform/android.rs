use std::{collections::BTreeSet, path::Path};

mod elf_preflight;
mod elf_validation;
mod java_sources;

use acacia_build::TargetPlatform;

use self::elf_validation::require_aarch64_runtime_shared_object;
use super::{
    artifact::{
        PlatformBuildArtifact, PlatformBuildCase, PlatformBuildObservations, PlatformFileArtifact,
    },
    inventory::{file, paths, read_file},
    process::{build_and_publish, run_platform_build_scenario},
};

const BUILD_ROOT: &str = "builds/aarch64-linux-android/release";
const LINKED_ROOT: &str = "builds/aarch64-linux-android/release/linked";
const BUNDLE_ROOT: &str = "builds/aarch64-linux-android/release/bundle";
const PROJECT_ROOT: &str = "builds/aarch64-linux-android/release/bundle/c11-platform-probe-android";
const MAIN_ROOT: &str = concat!(
    "builds/aarch64-linux-android/release/bundle/",
    "c11-platform-probe-android/app/src/main"
);
const EXPECTED_LINKED_FILES: [&str; 5] = [
    "data/catalog.bin",
    "data/groups/default.group",
    "data/runtime.bin",
    "data/worlds/main.bin",
    "libacacia_runtime.so",
];
const NATIVE_ACTIVITY_ENTRY_EXPORT: &str = "ANativeActivity_onCreate";
/// Gradle's published SHA-256 of the Gradle 9.8.2 wrapper jar.
const REVIEWED_GRADLE_WRAPPER_JAR_DIGEST: &str =
    "sha256:3b8a25775a69158b5ad2b1d17a80a88dc7b40a352a73eb27d06c612a7ce68e98";

#[test]
#[ignore = "requires Android toolchain and complete-descendant-containment capability preflight"]
fn real_android_release_build_stages_exact_producer_artifacts() {
    run_platform_build_scenario(PlatformBuildCase::AndroidRelease, inspect_android_release)
        .expect("real Android release build must satisfy the reviewed staging contract");
}

#[test]
#[ignore = "invoked only as the isolated Android platform-build worker"]
fn android_release_build_worker() {
    build_and_publish(
        PlatformBuildCase::AndroidRelease,
        TargetPlatform::Android,
        project_android_release,
    );
}

fn inspect_android_release(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    artifact.validate_header(PlatformBuildCase::AndroidRelease)?;
    let projected = project_android_release(workspace_root, artifact);
    if artifact.observations()? != &projected {
        return Err(format!(
            "Android worker observations differ from independent parent projection: \
             worker={:#?}, parent={projected:#?}",
            artifact.observations()?
        ));
    }
    let PlatformBuildObservations::Android {
        gradle_project,
        runtime_library_machine,
        runtime_library_provenance,
        staging_provenance,
    } = projected
    else {
        unreachable!("Android projector always returns Android observations")
    };
    let expected = [
        (
            "gradle-project.projection",
            gradle_project,
            "the required settings, manifest entries, sources, and assets",
        ),
        (
            "runtime-library.machine",
            runtime_library_machine,
            "AArch64 in arm64-v8a/libacacia_runtime.so",
        ),
        (
            "runtime-library.provenance",
            runtime_library_provenance,
            "the independently inspected retained producer artifact",
        ),
        (
            "staging.provenance",
            staging_provenance,
            "every producer-derived staged runtime, data, and script file length and digest equals its retained producer artifact",
        ),
    ];
    let mismatches = expected
        .into_iter()
        .filter_map(|(id, actual, expected)| {
            (actual != expected).then(|| format!("{id}: {actual}"))
        })
        .collect::<Vec<_>>();
    if mismatches.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Android release observation mismatch(es): {}",
            mismatches.join("; ")
        ))
    }
}

fn project_android_release(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> PlatformBuildObservations {
    PlatformBuildObservations::Android {
        gradle_project: project(
            "the required settings, manifest entries, sources, and assets",
            validate_android_project(workspace_root, artifact),
        ),
        runtime_library_machine: project(
            "AArch64 in arm64-v8a/libacacia_runtime.so",
            validate_runtime_machine(workspace_root, artifact),
        ),
        runtime_library_provenance: project(
            "the independently inspected retained producer artifact",
            validate_runtime_provenance(workspace_root, artifact),
        ),
        staging_provenance: project(
            "every producer-derived staged runtime, data, and script file length and digest equals its retained producer artifact",
            validate_staging_provenance(workspace_root, artifact),
        ),
    }
}

fn validate_android_identity(artifact: &PlatformBuildArtifact) -> Result<(), String> {
    if let Some(error) = &artifact.build_error {
        return Err(error.clone());
    }
    if artifact.rust_target == "aarch64-linux-android"
        && artifact.build_root == BUILD_ROOT
        && artifact.linked_root == LINKED_ROOT
        && artifact.bundle_root == BUNDLE_ROOT
    {
        Ok(())
    } else {
        Err(format!(
            "build identity differs from the reviewed arm64 release layout: {artifact:#?}"
        ))
    }
}

fn validate_android_project(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    validate_android_identity(artifact)?;
    validate_generated_project(workspace_root, artifact)?;
    let expected_bundle = expected_android_bundle(workspace_root, artifact)?;
    validate_android_asset_manifest(workspace_root, artifact, &expected_bundle)?;
    validate_bundle_inventory(artifact, &expected_bundle)
}

fn validate_runtime_machine(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    let staged = file(
        &artifact.bundle_files,
        &format!("{MAIN_ROOT}/jniLibs/arm64-v8a/libacacia_runtime.so"),
    )?;
    require_aarch64_runtime_shared_object(
        &read_file(workspace_root, staged)?,
        "staged Android runtime",
        NATIVE_ACTIVITY_ENTRY_EXPORT,
    )
}

fn validate_runtime_provenance(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    let runtime_source = file(
        &artifact.linked_files,
        &format!("{LINKED_ROOT}/libacacia_runtime.so"),
    )?;
    let runtime_staged = file(
        &artifact.bundle_files,
        &format!("{MAIN_ROOT}/jniLibs/arm64-v8a/libacacia_runtime.so"),
    )?;
    assert_same_artifact(runtime_source, runtime_staged, "Android runtime staging")?;
    require_aarch64_runtime_shared_object(
        &read_file(workspace_root, runtime_source)?,
        "linked Android runtime",
        NATIVE_ACTIVITY_ENTRY_EXPORT,
    )
}

fn validate_staging_provenance(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    validate_android_identity(artifact)?;
    let runtime_source = file(
        &artifact.linked_files,
        &format!("{LINKED_ROOT}/libacacia_runtime.so"),
    )?;
    let runtime_staged = file(
        &artifact.bundle_files,
        &format!("{MAIN_ROOT}/jniLibs/arm64-v8a/libacacia_runtime.so"),
    )?;
    assert_same_artifact(runtime_source, runtime_staged, "Android runtime staging")?;
    validate_linked_inventory(artifact)?;
    for required in ["data/runtime.bin", "data/catalog.bin"] {
        file(&artifact.linked_files, &format!("{LINKED_ROOT}/{required}"))?;
        file(
            &artifact.bundle_files,
            &format!("{MAIN_ROOT}/assets/{required}"),
        )?;
    }

    let expected_bundle = expected_android_bundle(workspace_root, artifact)?;
    validate_android_asset_manifest(workspace_root, artifact, &expected_bundle)?;
    validate_bundle_inventory(artifact, &expected_bundle)
}

fn expected_android_bundle(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<BTreeSet<String>, String> {
    let mut expected_bundle = static_bundle_paths();
    map_data_artifacts(artifact, &mut expected_bundle)?;
    map_script_artifacts(workspace_root, artifact, &mut expected_bundle)?;
    Ok(expected_bundle)
}

fn validate_bundle_inventory(
    artifact: &PlatformBuildArtifact,
    expected_bundle: &BTreeSet<String>,
) -> Result<(), String> {
    let observed = paths(&artifact.bundle_files)
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if observed != *expected_bundle {
        return Err(format!(
            "Android bundle inventory differs from the exact producer projection:\nexpected {expected_bundle:#?}\nobserved {observed:#?}"
        ));
    }
    Ok(())
}

fn project(expected: &str, result: Result<(), String>) -> String {
    match result {
        Ok(()) => expected.to_owned(),
        Err(error) => error,
    }
}

fn validate_linked_inventory(artifact: &PlatformBuildArtifact) -> Result<(), String> {
    let expected = EXPECTED_LINKED_FILES
        .into_iter()
        .map(|relative| format!("{LINKED_ROOT}/{relative}"))
        .collect::<BTreeSet<_>>();
    let observed = paths(&artifact.linked_files)
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if observed != expected {
        return Err(format!(
            "Android producer inventory differs from the reviewed C#-free fixture:\nexpected \
             {expected:#?}\nobserved {observed:#?}"
        ));
    }
    Ok(())
}

fn static_bundle_paths() -> BTreeSet<String> {
    [
        format!("{PROJECT_ROOT}/settings.gradle"),
        format!("{PROJECT_ROOT}/build.gradle"),
        format!("{PROJECT_ROOT}/app/build.gradle"),
        format!("{PROJECT_ROOT}/local.properties"),
        format!("{PROJECT_ROOT}/gradlew"),
        format!("{PROJECT_ROOT}/gradlew.bat"),
        format!("{PROJECT_ROOT}/gradle/wrapper/gradle-wrapper.jar"),
        format!("{PROJECT_ROOT}/gradle/wrapper/gradle-wrapper.properties"),
        format!("{MAIN_ROOT}/AndroidManifest.xml"),
        format!("{MAIN_ROOT}/jniLibs/arm64-v8a/libacacia_runtime.so"),
        format!("{MAIN_ROOT}/assets/acacia_asset_manifest.txt"),
    ]
    .into_iter()
    .chain(java_sources::REVIEWED_SOURCE_DIGESTS.map(|(name, _)| java_sources::bundled_path(name)))
    .collect()
}

fn map_data_artifacts(
    artifact: &PlatformBuildArtifact,
    expected_bundle: &mut BTreeSet<String>,
) -> Result<(), String> {
    let data_prefix = format!("{LINKED_ROOT}/data/");
    for source in &artifact.linked_files {
        let Some(relative) = source.path.strip_prefix(&data_prefix) else {
            continue;
        };
        let staged_path = format!("{MAIN_ROOT}/assets/data/{relative}");
        let staged = file(&artifact.bundle_files, &staged_path)?;
        assert_same_artifact(source, staged, "Android data staging")?;
        expected_bundle.insert(staged_path);
    }
    Ok(())
}

fn map_script_artifacts(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
    expected_bundle: &mut BTreeSet<String>,
) -> Result<(), String> {
    let script_prefix = format!("{LINKED_ROOT}/scripts/");
    let mut scripts = artifact
        .linked_files
        .iter()
        .filter_map(|artifact| {
            artifact
                .path
                .strip_prefix(&script_prefix)
                .map(|name| (name, artifact))
        })
        .collect::<Vec<_>>();
    scripts.sort_by(|left, right| left.0.cmp(right.0));
    if let Some((nested, _)) = scripts.iter().find(|(name, _)| name.contains('/')) {
        return Err(format!(
            "Android script producer `{nested}` is nested but the staging contract accepts direct files only"
        ));
    }

    let mut managed_library = None;
    for (name, source) in scripts {
        let extension = Path::new(name)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        if extension == "so" {
            if managed_library.replace((name, source)).is_some() {
                return Err(
                    "Android build produced more than one managed shared library".to_owned(),
                );
            }
            continue;
        }
        if matches!(extension, "dbg" | "pdb" | "xml") {
            continue;
        }

        let staged_path = format!("{MAIN_ROOT}/assets/scripts/{name}");
        let staged = file(&artifact.bundle_files, &staged_path)?;
        assert_same_artifact(source, staged, "Android script-data staging")?;
        expected_bundle.insert(staged_path);
    }

    if let Some((_, source)) = managed_library {
        let staged_path = format!("{MAIN_ROOT}/jniLibs/arm64-v8a/libacacia_managed_scripts.so");
        let staged = file(&artifact.bundle_files, &staged_path)?;
        assert_same_artifact(source, staged, "Android managed-library staging")?;
        require_aarch64_runtime_shared_object(
            &read_file(workspace_root, source)?,
            "linked Android managed library",
            "acacia_managed_init",
        )?;
        require_aarch64_runtime_shared_object(
            &read_file(workspace_root, staged)?,
            "staged Android managed library",
            "acacia_managed_init",
        )?;
        expected_bundle.insert(staged_path);
    }
    Ok(())
}

fn validate_android_asset_manifest(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
    expected_bundle: &BTreeSet<String>,
) -> Result<(), String> {
    let manifest_path = format!("{MAIN_ROOT}/assets/acacia_asset_manifest.txt");
    let manifest = read_utf8(
        workspace_root,
        file(&artifact.bundle_files, &manifest_path)?,
    )?;
    let assets_prefix = format!("{MAIN_ROOT}/assets/");
    let expected = expected_bundle
        .iter()
        .filter_map(|path| path.strip_prefix(&assets_prefix))
        .filter(|path| *path != "acacia_asset_manifest.txt")
        .collect::<Vec<_>>()
        .join("\n");
    if manifest != expected {
        return Err(format!(
            "Android asset manifest differs from the exact sorted asset inventory:\nexpected {expected:?}\nobserved {manifest:?}"
        ));
    }
    Ok(())
}

fn validate_generated_project(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    let (compile_sdk, compile_sdk_minor, build_tools) = android_tool_pins()?;

    let required = |path: String, needles: &[&str]| -> Result<(), String> {
        let observed = read_utf8(workspace_root, file(&artifact.bundle_files, &path)?)?;
        require_text(&path, &observed, needles)
    };
    required(
        format!("{PROJECT_ROOT}/settings.gradle"),
        &[
            "rootProject.name = \"c11-platform-probe\"\n",
            "include \":app\"\n",
        ],
    )?;
    required(
        format!("{PROJECT_ROOT}/build.gradle"),
        &["id \"com.android.application\" version \""],
    )?;
    required(
        format!("{PROJECT_ROOT}/app/build.gradle"),
        &[
            "id \"com.android.application\"\n",
            "namespace = \"com.acacia.c11_platform_probe\"\n",
            "applicationId = \"com.acacia.c11_platform_probe\"\n",
            &format!("compileSdk = {compile_sdk}\n"),
            &format!("compileSdkMinor = {compile_sdk_minor}\n"),
            &format!("buildToolsVersion = \"{build_tools}\"\n"),
            "enableKotlin = false\n",
            "minSdk = ",
            "targetSdk = ",
        ],
    )?;
    let manifest_path = format!("{MAIN_ROOT}/AndroidManifest.xml");
    let manifest = read_utf8(
        workspace_root,
        file(&artifact.bundle_files, &manifest_path)?,
    )?;
    require_text(
        &manifest_path,
        &manifest,
        &[
            "android:hasCode=\"true\"",
            "android:label=\"c11-platform-probe\"",
            "android:name=\"android.app.NativeActivity\"",
            "android:exported=\"true\"",
            "android:name=\"android.app.lib_name\" android:value=\"acacia_runtime\"",
            "android.intent.action.MAIN",
            "android.intent.category.LAUNCHER",
        ],
    )?;
    java_sources::validate(workspace_root, &artifact.bundle_files)?;
    // A release package asks for no permission; only a test transport may.
    if manifest.contains("<uses-permission") {
        return Err(format!(
            "generated Android file `{manifest_path}` requests a permission"
        ));
    }
    required(
        format!("{PROJECT_ROOT}/gradle/wrapper/gradle-wrapper.properties"),
        &["distributionSha256Sum=", "validateDistributionUrl=true\n"],
    )?;
    let jar = file(
        &artifact.bundle_files,
        &format!("{PROJECT_ROOT}/gradle/wrapper/gradle-wrapper.jar"),
    )?;
    read_file(workspace_root, jar)?;
    if jar.digest.as_str() != REVIEWED_GRADLE_WRAPPER_JAR_DIGEST {
        return Err(format!(
            "generated Gradle wrapper jar is {}, not the reviewed {REVIEWED_GRADLE_WRAPPER_JAR_DIGEST}",
            jar.digest
        ));
    }

    let sdk_root = artifact.android_sdk_root.as_deref().ok_or_else(|| {
        "Android build artifact does not bind the retained Android SDK root".to_owned()
    })?;
    let sdk_root = encode_java_properties_value(sdk_root);
    assert_exact_text(
        workspace_root,
        artifact,
        &format!("{PROJECT_ROOT}/local.properties"),
        &format!("sdk.dir={sdk_root}\n"),
    )?;
    Ok(())
}

fn encode_java_properties_value(value: &str) -> String {
    let mut encoded = String::new();
    for (index, character) in value.chars().enumerate() {
        match character {
            '\\' => encoded.push_str("\\\\"),
            '\t' => encoded.push_str("\\t"),
            '\n' => encoded.push_str("\\n"),
            '\r' => encoded.push_str("\\r"),
            '\u{000c}' => encoded.push_str("\\f"),
            ' ' if index == 0 => encoded.push_str("\\ "),
            '=' | ':' | '#' | '!' => {
                encoded.push('\\');
                encoded.push(character);
            }
            character if character.is_ascii() && !character.is_ascii_control() => {
                encoded.push(character);
            }
            character => {
                let mut units = [0_u16; 2];
                for unit in character.encode_utf16(&mut units) {
                    encoded.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    encoded
}

fn assert_exact_text(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
    path: &str,
    expected: &str,
) -> Result<(), String> {
    let observed = read_utf8(workspace_root, file(&artifact.bundle_files, path)?)?;
    if observed != expected {
        return Err(format!(
            "generated Android file `{path}` differs from the reviewed bytes"
        ));
    }
    Ok(())
}

/// The compile SDK's API level and minor API level and the build tools
/// `.config/dev-tools.toml` pins. A scenario's `workspace_root` is its own
/// project, so the pins come from this checkout.
fn android_tool_pins() -> Result<(String, String, String), String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/dev-tools.toml");
    let pins = std::fs::read_to_string(&path)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    let tools: toml::Table =
        toml::from_str(&pins).map_err(|error| format!("parse .config/dev-tools.toml: {error}"))?;
    let pin = |name: &str| {
        tools
            .get(name)
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("`{name}` is not a string in .config/dev-tools.toml"))
    };
    let build_tools = pin("android-build-tools")?;
    let platform = pin("android-platform")?;
    let (compile_sdk, compile_sdk_minor) = platform
        .strip_prefix("android-")
        .and_then(|level| level.split_once('.'))
        .ok_or_else(|| format!("`{platform}` does not name an Android API and minor level"))?;
    Ok((
        compile_sdk.to_owned(),
        compile_sdk_minor.to_owned(),
        build_tools.to_owned(),
    ))
}

fn require_text(path: &str, observed: &str, needles: &[&str]) -> Result<(), String> {
    let missing = needles
        .iter()
        .filter(|needle| !observed.contains(**needle))
        .collect::<Vec<_>>();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("generated Android file `{path}` lacks {missing:?}"))
    }
}

fn read_utf8(workspace_root: &Path, artifact: &PlatformFileArtifact) -> Result<String, String> {
    String::from_utf8(read_file(workspace_root, artifact)?)
        .map_err(|_| format!("platform artifact `{}` is not UTF-8", artifact.path))
}

fn assert_same_artifact(
    source: &PlatformFileArtifact,
    staged: &PlatformFileArtifact,
    label: &str,
) -> Result<(), String> {
    if source.byte_length != staged.byte_length || source.digest != staged.digest {
        return Err(format!(
            "{label} changed producer bytes: source {source:#?}, staged {staged:#?}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
