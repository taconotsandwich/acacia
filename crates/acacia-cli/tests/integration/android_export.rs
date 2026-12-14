use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Read as _,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use acacia_build::{BuildProfile, TargetPlatform, bundle};
use goblin::elf::{
    Elf, ProgramHeader,
    dynamic::DF_1_PIE,
    header::{ELFCLASS64, ELFDATA2LSB, EM_AARCH64, ET_DYN},
    program_header::{PF_X, PT_DYNAMIC, PT_INTERP, PT_LOAD},
    section_header::SHN_UNDEF,
    sym::{STB_GLOBAL, STB_WEAK, STT_FUNC, STV_DEFAULT, STV_PROTECTED},
};
use zip::ZipArchive;

use super::{export_support, support};

const APK_ASSEMBLY_TIMEOUT: Duration = Duration::from_secs(600);
const DEVICE_RUN_TIMEOUT: Duration = Duration::from_secs(180);

const EXPECTED_PACKAGE_ID: &str = "com.acacia.sample_2d_minimal";

const EXPECTED_RUNTIME_EXPORTS: [&str; 1] = ["ANativeActivity_onCreate"];

const EXPECTED_JAVA_SOURCES: [&str; 4] = [
    "AudioFocus.java",
    "AudioDevices.java",
    "MidiConnection.java",
    "MidiDeviceOwner.java",
];

const EXPECTED_DATA_ASSETS: [&str; 4] = [
    "data/catalog.bin",
    "data/groups/default.group",
    "data/runtime.bin",
    "data/worlds/main.bin",
];

#[test]
#[ignore = "requires Android SDK/NDK and offline Gradle/AGP repository; runs in android.cli-export"]
fn android_export_builds_valid_apk_bundle() {
    let cargo_lock = export_support::CargoLockSnapshot::capture(&support::workspace_root());
    let _exported = export_and_assemble_apk("android-cli-export");
    cargo_lock.assert_unchanged();
}

#[test]
#[ignore = "requires connected Android device/emulator (ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID); runs in android.cli-export-device"]
fn android_export_device_launches_and_renders() {
    let cargo_lock = export_support::CargoLockSnapshot::capture(&support::workspace_root());
    let exported = export_and_assemble_apk("android-cli-export-device");

    let runner = resolve_target_device_runner();
    let device_log = exported.logs_dir.join("android-device.log");
    let mut command = Command::new(&runner);
    command
        .arg("android")
        .arg("--apk")
        .arg(&exported.apk_path)
        .arg("--package")
        .arg(EXPECTED_PACKAGE_ID)
        .arg("--timeout-secs")
        .arg("120")
        .arg("--log-out")
        .arg(&device_log)
        .arg("--expect-log")
        .arg("extracted ")
        .arg("--expect-log")
        .arg("starting Acacia project 'sample-2d-minimal'")
        .arg("--expect-log")
        .arg("graphics backend:")
        .arg("--expect-log")
        .arg("loaded startup node ");

    let deadline = Instant::now() + DEVICE_RUN_TIMEOUT;
    let output =
        acacia_process_supervisor::run_captured(&mut command, "target-device-runner", Some(deadline), &|| false)
            .unwrap_or_else(|error| panic!("run target-device-runner android: {error}"));
    assert!(
        output.status.success(),
        "target-device-runner android failed ({}):\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let captured =
        fs::read_to_string(&device_log).unwrap_or_else(|error| panic!("read {}: {error}", device_log.display()));
    assert!(
        captured.contains("starting Acacia project 'sample-2d-minimal'"),
        "missing startup banner in logcat\n{captured}"
    );
    assert!(
        captured.contains("graphics backend:"),
        "missing graphics backend in logcat\n{captured}"
    );
    assert!(
        captured.contains("loaded startup node ") && captured.contains("from assets/worlds/main.acacia"),
        "missing startup world log in logcat\n{captured}"
    );

    cargo_lock.assert_unchanged();
}

struct ExportedAndroidApk {
    _staged: tempfile::TempDir,
    logs_dir: PathBuf,
    apk_path: PathBuf,
}

fn export_and_assemble_apk(staging_name: &str) -> ExportedAndroidApk {
    support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));
    let (staged, project) = export_support::stage_sample_2d(
        staging_name,
        &["acacia-window", "acacia-platform-build", "acacia-platform-android"],
    );
    let name = export_support::sample_project_name();
    let logs_dir = staged.path().join("logs");
    fs::create_dir_all(&logs_dir).expect("create Android export log directory");

    let build_logs =
        export_support::run_acacia_build(&project, &["--target", "android", "--profile", "dev"], &logs_dir);
    assert!(
        build_logs.contains("bundled Android Gradle project"),
        "unexpected acacia android build output\n{build_logs}"
    );

    let target_root = project
        .join("builds")
        .join(TargetPlatform::Android.as_str())
        .join(BuildProfile::Dev.cargo_profile());
    let linked_dir = target_root.join("linked");
    let gradle_project = target_root.join("bundle").join(format!("{name}-android"));

    let linked_so_bytes = read_bytes(&linked_dir.join("libacacia_runtime.so"));
    validate_aarch64_elf(
        &linked_so_bytes,
        "linked/libacacia_runtime.so",
        &EXPECTED_RUNTIME_EXPORTS,
    );

    validate_gradle_project(&gradle_project, name, &linked_so_bytes);

    let apk_path = bundle::assemble_mobile_application(
        &gradle_project,
        name,
        TargetPlatform::Android,
        BuildProfile::Dev,
        Some(Instant::now() + APK_ASSEMBLY_TIMEOUT),
        &|| false,
    )
    .unwrap_or_else(|error| panic!("assemble Android debug APK at {}: {error}", gradle_project.display()));

    validate_apk(&apk_path, &gradle_project, &linked_so_bytes);

    ExportedAndroidApk {
        _staged: staged,
        logs_dir,
        apk_path,
    }
}

fn validate_gradle_project(gradle_project: &Path, name: &str, linked_so_bytes: &[u8]) {
    for required in [
        "settings.gradle",
        "build.gradle",
        "local.properties",
        bundle::GRADLE_WRAPPER,
        "gradle/wrapper/gradle-wrapper.jar",
        "gradle/wrapper/gradle-wrapper.properties",
        "app/build.gradle",
        "app/src/main/AndroidManifest.xml",
        "app/src/main/assets/acacia_asset_manifest.txt",
        "app/src/main/jniLibs/arm64-v8a/libacacia_runtime.so",
    ] {
        assert!(
            gradle_project.join(required).is_file(),
            "missing exported Android project file `{required}` under {}",
            gradle_project.display()
        );
    }

    let settings = read_string(&gradle_project.join("settings.gradle"));
    assert!(
        settings.contains(&format!("rootProject.name = \"{name}\"")),
        "unexpected settings.gradle:\n{settings}"
    );

    let app_gradle = read_string(&gradle_project.join("app/build.gradle"));
    assert!(
        app_gradle.contains(&format!("namespace = \"{EXPECTED_PACKAGE_ID}\"")),
        "unexpected Android namespace in app/build.gradle:\n{app_gradle}"
    );
    assert!(
        app_gradle.contains(&format!("applicationId = \"{EXPECTED_PACKAGE_ID}\"")),
        "unexpected applicationId in app/build.gradle:\n{app_gradle}"
    );

    let manifest = read_string(&gradle_project.join("app/src/main/AndroidManifest.xml"));
    assert!(
        manifest.contains(&format!("android:label=\"{name}\"")),
        "missing android:label in manifest:\n{manifest}"
    );
    assert!(
        manifest.contains("android:name=\"android.app.NativeActivity\""),
        "missing NativeActivity in manifest:\n{manifest}"
    );
    assert!(
        manifest.contains("android:name=\"android.app.lib_name\" android:value=\"acacia_runtime\""),
        "missing acacia_runtime lib_name metadata in manifest:\n{manifest}"
    );
    assert!(
        manifest.contains("android.intent.action.MAIN") && manifest.contains("android.intent.category.LAUNCHER"),
        "missing launcher intent filter in manifest:\n{manifest}"
    );
    assert!(
        !manifest.contains("android.permission.INTERNET"),
        "game export manifest must not inject test-only INTERNET permission:\n{manifest}"
    );

    let java_dir = gradle_project.join("app/src/main/java/com/acacia/audio");
    for source in EXPECTED_JAVA_SOURCES {
        let path = java_dir.join(source);
        assert!(path.is_file(), "missing Android audio Java helper {}", path.display());
        assert!(!fs::read_to_string(&path).expect("java source UTF-8").trim().is_empty());
    }

    let jni_so_bytes = read_bytes(&gradle_project.join("app/src/main/jniLibs/arm64-v8a/libacacia_runtime.so"));
    assert_eq!(
        jni_so_bytes, linked_so_bytes,
        "staged jniLibs libacacia_runtime.so drifted from linked build output"
    );

    let assets_dir = gradle_project.join("app/src/main/assets");
    let asset_manifest = read_string(&assets_dir.join("acacia_asset_manifest.txt"));
    let manifest_entries: Vec<&str> = asset_manifest.lines().collect();
    assert_eq!(
        manifest_entries, EXPECTED_DATA_ASSETS,
        "unexpected Android asset manifest contents: {manifest_entries:?}"
    );
    for rel in EXPECTED_DATA_ASSETS {
        assert!(
            assets_dir.join(rel).is_file(),
            "missing staged asset `{rel}` under {}",
            assets_dir.display()
        );
    }
}

fn validate_apk(apk_path: &Path, gradle_project: &Path, linked_so_bytes: &[u8]) {
    let file = File::open(apk_path).unwrap_or_else(|error| panic!("open APK {}: {error}", apk_path.display()));
    let mut archive = ZipArchive::new(file).unwrap_or_else(|error| panic!("parse APK zip: {error}"));

    let mut entries = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("read APK zip entry");
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().expect("valid ZIP entry name").into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).expect("decompress APK zip entry");
        entries.insert(name, bytes);
    }

    let manifest_bytes = entries
        .get("AndroidManifest.xml")
        .expect("APK must contain compiled AndroidManifest.xml");
    assert!(
        manifest_bytes.len() > 32,
        "compiled AndroidManifest.xml in APK is unexpectedly tiny"
    );
    assert!(
        contains_utf16_le(manifest_bytes, EXPECTED_PACKAGE_ID),
        "compiled AndroidManifest.xml in APK missing `{EXPECTED_PACKAGE_ID}`"
    );
    assert!(
        contains_utf16_le(manifest_bytes, "android.app.NativeActivity"),
        "compiled AndroidManifest.xml in APK missing NativeActivity"
    );

    let classes_dex = entries.get("classes.dex").expect("APK must contain classes.dex");
    assert!(classes_dex.starts_with(b"dex\n"), "classes.dex has invalid DEX magic");
    assert!(
        !entries
            .get("resources.arsc")
            .expect("APK missing resources.arsc")
            .is_empty(),
        "APK resources.arsc must not be empty"
    );

    let apk_so = entries
        .get("lib/arm64-v8a/libacacia_runtime.so")
        .expect("APK missing lib/arm64-v8a/libacacia_runtime.so");
    validate_aarch64_elf(
        apk_so,
        "apk/lib/arm64-v8a/libacacia_runtime.so",
        &EXPECTED_RUNTIME_EXPORTS,
    );
    assert_eq!(
        apk_so.len(),
        linked_so_bytes.len(),
        "APK lib/arm64-v8a/libacacia_runtime.so byte length differs from linked library"
    );

    let assets_dir = gradle_project.join("app/src/main/assets");
    let apk_manifest = entries
        .get("assets/acacia_asset_manifest.txt")
        .expect("APK missing assets/acacia_asset_manifest.txt");
    assert_eq!(
        apk_manifest,
        &read_bytes(&assets_dir.join("acacia_asset_manifest.txt")),
        "APK assets/acacia_asset_manifest.txt drifted"
    );

    let staged_data_files: BTreeSet<&str> = EXPECTED_DATA_ASSETS.into_iter().collect();
    for rel in staged_data_files {
        let apk_entry = format!("assets/{rel}");
        let packed = entries
            .get(&apk_entry)
            .unwrap_or_else(|| panic!("APK missing `{apk_entry}`"));
        let expected = read_bytes(&assets_dir.join(rel));
        assert_eq!(packed, &expected, "APK entry `{apk_entry}` differs from staged asset");
    }
}

fn contains_utf16_le(haystack: &[u8], needle: &str) -> bool {
    let encoded: Vec<u8> = needle.encode_utf16().flat_map(u16::to_le_bytes).collect();
    !encoded.is_empty()
        && haystack
            .windows(encoded.len())
            .any(|window| window == encoded.as_slice())
}

fn validate_aarch64_elf(bytes: &[u8], label: &str, required_exports: &[&str]) {
    let elf = Elf::parse(bytes).unwrap_or_else(|error| panic!("{label} is not a parseable ELF object: {error}"));
    assert_eq!(elf.header.e_ident[4], ELFCLASS64, "{label} must be ELF64");
    assert_eq!(elf.header.e_ident[5], ELFDATA2LSB, "{label} must be little-endian");
    assert_eq!(elf.header.e_type, ET_DYN, "{label} must be a shared object (ET_DYN)");
    assert_eq!(elf.header.e_machine, EM_AARCH64, "{label} must target AArch64");
    assert!(
        !elf.program_headers.iter().any(|header| header.p_type == PT_INTERP),
        "{label} must not embed PT_INTERP"
    );
    assert!(
        !elf.dynamic
            .as_ref()
            .is_some_and(|dynamic| dynamic.info.flags_1 & DF_1_PIE != 0),
        "{label} must not carry DF_1_PIE"
    );

    let byte_length = u64::try_from(bytes.len()).expect("ELF fits u64");
    for header in elf.program_headers.iter().filter(|h| h.p_type == PT_LOAD) {
        assert!(
            header.p_filesz <= header.p_memsz,
            "{label} load segment p_filesz > p_memsz"
        );
        let end = header.p_offset.checked_add(header.p_filesz).expect("load end overflow");
        assert!(end <= byte_length, "{label} load segment extends past ELF bytes");
    }
    let load_segments: Vec<&ProgramHeader> = elf
        .program_headers
        .iter()
        .filter(|h| h.p_type == PT_LOAD && h.p_filesz > 0)
        .collect();
    assert!(
        load_segments.iter().any(|h| h.p_flags & PF_X != 0),
        "{label} has no executable load segment"
    );
    let dynamic_segments: Vec<&ProgramHeader> = elf
        .program_headers
        .iter()
        .filter(|h| h.p_type == PT_DYNAMIC && h.p_filesz > 0)
        .collect();
    assert_eq!(dynamic_segments.len(), 1, "{label} must have one PT_DYNAMIC segment");
    assert!(
        load_segments.iter().any(|load| {
            range_contains(
                load.p_offset,
                load.p_filesz,
                dynamic_segments[0].p_offset,
                dynamic_segments[0].p_filesz,
            ) && range_contains(
                load.p_vaddr,
                load.p_memsz,
                dynamic_segments[0].p_vaddr,
                dynamic_segments[0].p_memsz,
            )
        }),
        "{label} PT_DYNAMIC segment must sit inside a PT_LOAD segment"
    );

    for export in required_exports {
        let exported = elf.dynsyms.iter().any(|symbol| {
            symbol.st_type() == STT_FUNC
                && matches!(symbol.st_bind(), STB_GLOBAL | STB_WEAK)
                && matches!(symbol.st_visibility(), STV_DEFAULT | STV_PROTECTED)
                && symbol.st_shndx != SHN_UNDEF as usize
                && elf.dynstrtab.get_at(symbol.st_name) == Some(*export)
                && load_segments.iter().any(|load| {
                    load.p_flags & PF_X != 0
                        && range_contains(load.p_vaddr, load.p_memsz, symbol.st_value, symbol.st_size.max(1))
                })
        });
        assert!(exported, "{label} missing exported function `{export}`");
    }
}

fn range_contains(owner_start: u64, owner_len: u64, nested_start: u64, nested_len: u64) -> bool {
    owner_start
        .checked_add(owner_len)
        .zip(nested_start.checked_add(nested_len))
        .is_some_and(|(owner_end, nested_end)| nested_start >= owner_start && nested_end <= owner_end)
}

fn resolve_target_device_runner() -> PathBuf {
    let raw = std::env::var_os("ACACIA_TARGET_DEVICE_RUNNER_PATH")
        .expect("ACACIA_TARGET_DEVICE_RUNNER_PATH must point to acacia-target-device-runner");
    let path = PathBuf::from(raw);
    assert!(
        path.is_file(),
        "ACACIA_TARGET_DEVICE_RUNNER_PATH {} does not exist",
        path.display()
    );
    path
}

fn read_bytes(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn read_string(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}
