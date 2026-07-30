use std::{collections::BTreeSet, path::Path};

mod elf_preflight;

use acacia_build::TargetPlatform;
use goblin::elf::{
    dynamic::DF_1_PIE,
    header::{ELFCLASS64, ELFDATA2LSB, EM_AARCH64, ET_DYN},
    program_header::{PF_X, PT_DYNAMIC, PT_INTERP, PT_LOAD},
    section_header::SHN_UNDEF,
    sym::{STB_GLOBAL, STB_WEAK, STT_FUNC, STV_DEFAULT, STV_PROTECTED},
    Elf,
};

use self::elf_preflight::preflight_aarch64_elf;
use super::{
    artifact::{PlatformBuildArtifact, PlatformBuildCase, PlatformFileArtifact},
    inventory::{file, paths, read_file},
    process::{build_and_publish, run_platform_build_scenario},
};

const BUILD_ROOT: &str = "build/aarch64-linux-android/release";
const LINKED_ROOT: &str = "build/aarch64-linux-android/release/linked";
const BUNDLE_ROOT: &str = "build/aarch64-linux-android/release/bundle";
const PROJECT_ROOT: &str = "build/aarch64-linux-android/release/bundle/C11PlatformProbe-android";
const MAIN_ROOT: &str = concat!(
    "build/aarch64-linux-android/release/bundle/",
    "C11PlatformProbe-android/app/src/main"
);
const EXPECTED_LINKED_FILES: [&str; 5] = [
    "data/catalog.bin",
    "data/groups/default.group",
    "data/runtime.bin",
    "data/worlds/main.bin",
    "libacacia_runtime.so",
];
const NATIVE_ACTIVITY_ENTRY_EXPORT: &str = "ANativeActivity_onCreate";

#[test]
#[ignore = "requires Android toolchain and complete-descendant-containment capability preflight"]
fn real_android_release_build_stages_exact_producer_artifacts() {
    run_platform_build_scenario(PlatformBuildCase::AndroidRelease, inspect_android_release)
        .expect("real Android release build must satisfy the reviewed staging contract");
}

#[test]
#[ignore = "invoked only as the isolated Android platform-build worker"]
fn android_release_build_worker() {
    build_and_publish(PlatformBuildCase::AndroidRelease, TargetPlatform::Android);
}

fn inspect_android_release(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    artifact.validate_header(PlatformBuildCase::AndroidRelease)?;
    if artifact.rust_target != "aarch64-linux-android"
        || artifact.build_root != BUILD_ROOT
        || artifact.linked_root != LINKED_ROOT
        || artifact.bundle_root != BUNDLE_ROOT
    {
        return Err(format!(
            "Android build identity differs from the reviewed arm64 release layout: {artifact:#?}"
        ));
    }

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
    )?;
    require_aarch64_runtime_shared_object(
        &read_file(workspace_root, runtime_staged)?,
        "staged Android runtime",
        NATIVE_ACTIVITY_ENTRY_EXPORT,
    )?;
    validate_linked_inventory(artifact)?;
    for required in ["data/runtime.bin", "data/catalog.bin"] {
        file(&artifact.linked_files, &format!("{LINKED_ROOT}/{required}"))?;
        file(
            &artifact.bundle_files,
            &format!("{MAIN_ROOT}/assets/{required}"),
        )?;
    }

    let mut expected_bundle = static_bundle_paths();
    map_data_artifacts(artifact, &mut expected_bundle)?;
    map_script_artifacts(workspace_root, artifact, &mut expected_bundle)?;
    validate_android_asset_manifest(workspace_root, artifact, &expected_bundle)?;
    validate_generated_project(workspace_root, artifact)?;

    let observed = paths(&artifact.bundle_files)
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if observed != expected_bundle {
        return Err(format!(
            "Android bundle inventory differs from the exact producer projection:\nexpected {expected_bundle:#?}\nobserved {observed:#?}"
        ));
    }
    Ok(())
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
        format!("{MAIN_ROOT}/AndroidManifest.xml"),
        format!("{MAIN_ROOT}/jniLibs/arm64-v8a/libacacia_runtime.so"),
        format!("{MAIN_ROOT}/assets/acacia_asset_manifest.txt"),
    ]
    .into_iter()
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
    assert_exact_text(
        workspace_root,
        artifact,
        &format!("{PROJECT_ROOT}/settings.gradle"),
        reviewed_settings_gradle(),
    )?;
    assert_exact_text(
        workspace_root,
        artifact,
        &format!("{PROJECT_ROOT}/build.gradle"),
        reviewed_root_build_gradle(),
    )?;
    assert_exact_text(
        workspace_root,
        artifact,
        &format!("{PROJECT_ROOT}/app/build.gradle"),
        reviewed_app_build_gradle(),
    )?;
    assert_exact_text(
        workspace_root,
        artifact,
        &format!("{MAIN_ROOT}/AndroidManifest.xml"),
        reviewed_android_manifest(),
    )?;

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

fn require_aarch64_runtime_shared_object(
    bytes: &[u8],
    label: &str,
    required_export: &str,
) -> Result<(), String> {
    preflight_aarch64_elf(bytes, label)?;
    let elf = Elf::parse(bytes)
        .map_err(|error| format!("{label} is not a parseable ELF object: {error}"))?;
    if elf.header.e_ident[4] != ELFCLASS64
        || elf.header.e_ident[5] != ELFDATA2LSB
        || elf.header.e_type != ET_DYN
        || elf.header.e_machine != EM_AARCH64
    {
        return Err(format!(
            "{label} is not a little-endian ELF64 AArch64 dynamic object"
        ));
    }
    if elf
        .program_headers
        .iter()
        .any(|header| header.p_type == PT_INTERP)
        || elf
            .dynamic
            .as_ref()
            .is_some_and(|dynamic| dynamic.info.flags_1 & DF_1_PIE != 0)
    {
        return Err(format!(
            "{label} is a PIE/interpreter-bearing object, not an Android shared library"
        ));
    }
    let byte_length = u64::try_from(bytes.len())
        .map_err(|_| format!("{label} byte length cannot be represented as an ELF64 file size"))?;
    for header in elf
        .program_headers
        .iter()
        .filter(|header| header.p_type == PT_LOAD)
    {
        if header.p_filesz > header.p_memsz {
            return Err(format!(
                "{label} has a load segment whose file size exceeds its memory size"
            ));
        }
        if header
            .p_offset
            .checked_add(header.p_filesz)
            .is_none_or(|end| end > byte_length)
        {
            return Err(format!(
                "{label} has a load segment whose file range extends past the object bytes"
            ));
        }
    }
    let load_segments = elf
        .program_headers
        .iter()
        .filter(|header| header.p_type == PT_LOAD && header.p_filesz > 0)
        .collect::<Vec<_>>();
    if !load_segments
        .iter()
        .any(|header| header.p_flags & PF_X != 0)
    {
        return Err(format!("{label} has no executable load segment"));
    }
    let dynamic_segments = elf
        .program_headers
        .iter()
        .filter(|header| header.p_type == PT_DYNAMIC && header.p_filesz > 0)
        .collect::<Vec<_>>();
    if dynamic_segments.len() != 1
        || !load_segments.iter().any(|load| {
            segment_contains_file(load, dynamic_segments[0])
                && segment_contains_memory(load, dynamic_segments[0])
        })
    {
        return Err(format!(
            "{label} does not have one dynamic table mapped by a load segment"
        ));
    }
    let exported_entry = elf.dynsyms.iter().any(|symbol| {
        symbol.st_type() == STT_FUNC
            && matches!(symbol.st_bind(), STB_GLOBAL | STB_WEAK)
            && matches!(symbol.st_visibility(), STV_DEFAULT | STV_PROTECTED)
            && symbol.st_shndx != SHN_UNDEF as usize
            && elf.dynstrtab.get_at(symbol.st_name) == Some(required_export)
            && load_segments.iter().any(|load| {
                load.p_flags & PF_X != 0
                    && range_contains(
                        load.p_vaddr,
                        load.p_memsz,
                        symbol.st_value,
                        symbol.st_size.max(1),
                    )
            })
    });
    if !exported_entry {
        return Err(format!(
            "{label} has no mapped exported function `{required_export}`"
        ));
    }
    Ok(())
}

fn segment_contains_file(
    owner: &goblin::elf::ProgramHeader,
    nested: &goblin::elf::ProgramHeader,
) -> bool {
    range_contains(
        owner.p_offset,
        owner.p_filesz,
        nested.p_offset,
        nested.p_filesz,
    )
}

fn segment_contains_memory(
    owner: &goblin::elf::ProgramHeader,
    nested: &goblin::elf::ProgramHeader,
) -> bool {
    range_contains(owner.p_vaddr, owner.p_memsz, nested.p_vaddr, nested.p_memsz)
}

fn range_contains(owner_start: u64, owner_len: u64, nested_start: u64, nested_len: u64) -> bool {
    owner_start
        .checked_add(owner_len)
        .zip(nested_start.checked_add(nested_len))
        .is_some_and(|(owner_end, nested_end)| {
            nested_start >= owner_start && nested_end <= owner_end
        })
}

fn reviewed_settings_gradle() -> &'static str {
    r#"pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}
rootProject.name = "C11PlatformProbe"
include ":app"
"#
}

fn reviewed_root_build_gradle() -> &'static str {
    r#"plugins {
    id "com.android.application" version "8.6.1" apply false
}
"#
}

fn reviewed_app_build_gradle() -> &'static str {
    r#"plugins {
    id "com.android.application"
}

android {
    namespace "com.acacia.c11platformprobe"
    compileSdk 35

    defaultConfig {
        applicationId "com.acacia.c11platformprobe"
        minSdk 26
        targetSdk 35
        versionCode 1
        versionName "1.0"
    }
}
"#
}

fn reviewed_android_manifest() -> &'static str {
    r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application
        android:allowBackup="false"
        android:hasCode="false"
        android:label="C11PlatformProbe">
        <activity
            android:name="android.app.NativeActivity"
            android:configChanges="keyboard|keyboardHidden|orientation|screenSize"
            android:exported="true"
            android:screenOrientation="fullSensor">
            <meta-data android:name="android.app.lib_name" android:value="acacia_runtime" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>
"#
}

#[cfg(test)]
mod tests;
