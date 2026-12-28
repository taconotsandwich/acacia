use std::path::Path;

use tempfile::TempDir;

use super::*;
use crate::manifest::{BundleNativeLibrary, BundleResource, BundleSection};
mod collisions;
mod containment;

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn library(source: &str, platforms: &[&str]) -> BundleNativeLibrary {
    BundleNativeLibrary {
        source: source.to_string(),
        platforms: platforms.iter().map(|token| token.to_string()).collect(),
    }
}

fn resource(source: &str, destination: Option<&str>) -> BundleResource {
    BundleResource {
        source: source.to_string(),
        destination: destination.map(str::to_string),
        platforms: Vec::new(),
    }
}

fn resource_for_platforms(source: &str, destination: Option<&str>, platforms: &[&str]) -> BundleResource {
    BundleResource {
        source: source.to_string(),
        destination: destination.map(str::to_string),
        platforms: platforms.iter().map(|token| token.to_string()).collect(),
    }
}

#[test]
fn editor_play_staging_lands_declared_libraries_and_resources_in_one_flat_directory() {
    let project = TempDir::new().unwrap();
    let payload = TempDir::new().unwrap();
    let payload_dir = payload.path().join("native-payload");
    write(&project.path().join("native/libvision.dylib"), "dylib");
    write(&project.path().join("models/face/weights.bin"), "weights");
    let bundle = BundleSection {
        native_libraries: vec![library("native/libvision.dylib", &["macos"])],
        resources: vec![resource("models/face", Some("Models/face"))],
        ..BundleSection::default()
    };

    stage_editor_play_native_payload(project.path(), &bundle, "macos", &payload_dir).unwrap();

    assert_eq!(
        std::fs::read_to_string(payload_dir.join("libvision.dylib")).unwrap(),
        "dylib",
        "a declared native library must be staged flat under its own file name"
    );
    assert_eq!(
        std::fs::read_to_string(payload_dir.join("Models/face/weights.bin")).unwrap(),
        "weights",
        "a declared resource tree must keep its shape under its declared destination"
    );
}

#[test]
fn editor_play_staging_skips_a_library_declared_for_another_platform() {
    let project = TempDir::new().unwrap();
    let payload = TempDir::new().unwrap();
    let payload_dir = payload.path().join("native-payload");
    write(&project.path().join("native/vision.dll"), "dll");
    let bundle = BundleSection {
        native_libraries: vec![library("native/vision.dll", &["windows"])],
        ..BundleSection::default()
    };

    stage_editor_play_native_payload(project.path(), &bundle, "macos", &payload_dir).unwrap();

    assert!(
        !payload_dir.join("vision.dll").exists(),
        "a Windows-only library must not be staged for a macOS play session"
    );
}

#[test]
fn editor_play_staging_skips_a_resource_declared_for_another_platform() {
    let project = TempDir::new().unwrap();
    let payload = TempDir::new().unwrap();
    let payload_dir = payload.path().join("native-payload");
    let bundle = BundleSection {
        resources: vec![resource_for_platforms(
            "models/windows-only.bin",
            Some("Models/windows-only.bin"),
            &["windows"],
        )],
        ..BundleSection::default()
    };

    stage_editor_play_native_payload(project.path(), &bundle, "macos", &payload_dir).unwrap();

    assert!(
        !payload_dir.exists(),
        "an incompatible resource must be skipped before its source is inspected"
    );
}

#[test]
fn editor_play_staging_reports_a_missing_source_by_its_declared_name() {
    let project = TempDir::new().unwrap();
    let payload = TempDir::new().unwrap();
    let bundle = BundleSection {
        native_libraries: vec![library("native/libvision.dylib", &[])],
        ..BundleSection::default()
    };

    let error = stage_editor_play_native_payload(project.path(), &bundle, "macos", payload.path()).unwrap_err();

    assert!(
        error.to_string().contains("native/libvision.dylib"),
        "a missing source must be named as the project declared it, got: {error}"
    );
}

#[test]
fn editor_play_staging_without_declarations_leaves_no_payload_behind() {
    let project = TempDir::new().unwrap();
    let payload = TempDir::new().unwrap();
    let payload_dir = payload.path().join("native-payload");

    stage_editor_play_native_payload(project.path(), &BundleSection::default(), "macos", &payload_dir).unwrap();

    assert!(
        !payload_dir.exists(),
        "staging nothing must not create an empty payload directory"
    );
}

#[test]
fn editor_play_staging_drops_a_file_whose_declaration_was_removed() {
    let project = TempDir::new().unwrap();
    let payload = TempDir::new().unwrap();
    let payload_dir = payload.path().join("native-payload");
    write(&project.path().join("native/libvision.dylib"), "dylib");
    let declared = BundleSection {
        native_libraries: vec![library("native/libvision.dylib", &[])],
        ..BundleSection::default()
    };
    stage_editor_play_native_payload(project.path(), &declared, "macos", &payload_dir).unwrap();
    assert!(payload_dir.join("libvision.dylib").exists());

    stage_editor_play_native_payload(project.path(), &BundleSection::default(), "macos", &payload_dir).unwrap();

    assert!(
        !payload_dir.join("libvision.dylib").exists(),
        "a library dropped from the manifest must not survive in the staged payload"
    );
}

#[test]
fn a_library_declared_for_linux_applies_to_every_linux_distribution_token() {
    let library = library("native/libvision.so", &["linux"]);

    for platform in ["linux", "steamos", "fedora", "ubuntu"] {
        assert!(
            native_library_applies(&library, platform),
            "a 'linux' declaration must cover the '{platform}' token"
        );
    }
    assert!(!native_library_applies(&library, "macos"));
}

#[test]
fn a_resource_declared_for_linux_applies_to_every_linux_distribution_token() {
    let resource = resource_for_platforms("models/face.bin", None, &["linux"]);

    for platform in ["linux", "steamos", "fedora", "ubuntu"] {
        assert!(
            resource_applies(&resource, platform),
            "a 'linux' declaration must cover the '{platform}' token"
        );
    }
    assert!(!resource_applies(&resource, "macos"));
}

#[test]
fn a_source_escaping_the_project_root_is_rejected() {
    for source in ["../outside.dylib", "/etc/passwd", "nested/../../outside.dylib"] {
        let error = declared_source_path(Path::new("/project"), "native library", source)
            .expect_err("a source escaping the project root must be rejected");
        assert!(
            error.to_string().contains(source),
            "the rejection must name the offending source '{source}'"
        );
    }
}

#[test]
fn resource_directory_staging_excludes_acaciaignore_matches_and_ignore_files() {
    let project = TempDir::new().unwrap();
    let payload = TempDir::new().unwrap();
    let payload_dir = payload.path().join("native-payload");
    write(&project.path().join(".acaciaignore"), "*.psd\nmodels/face/raw/\n");
    write(&project.path().join("models/face/.acaciaignore"), "!keep.psd\n");
    write(&project.path().join("models/face/weights.bin"), "weights");
    write(&project.path().join("models/face/scratch.psd"), "scratch");
    write(&project.path().join("models/face/keep.psd"), "keep");
    write(&project.path().join("models/face/raw/source.bin"), "raw");
    let bundle = BundleSection {
        resources: vec![resource("models/face", Some("Models/face"))],
        ..BundleSection::default()
    };

    stage_editor_play_native_payload(project.path(), &bundle, "macos", &payload_dir).unwrap();

    assert!(payload_dir.join("Models/face/weights.bin").is_file());
    assert!(payload_dir.join("Models/face/keep.psd").is_file());
    assert!(!payload_dir.join("Models/face/scratch.psd").exists());
    assert!(!payload_dir.join("Models/face/raw").exists());
    assert!(!payload_dir.join("Models/face/.acaciaignore").exists());
}

#[test]
fn resource_directory_staging_fails_on_invalid_acaciaignore() {
    let project = TempDir::new().unwrap();
    let payload = TempDir::new().unwrap();
    write(&project.path().join(".acaciaignore"), "[z-a]\n");
    write(&project.path().join("models/face/weights.bin"), "weights");
    let bundle = BundleSection {
        resources: vec![resource("models/face", Some("Models/face"))],
        ..BundleSection::default()
    };

    let error = stage_editor_play_native_payload(project.path(), &bundle, "macos", payload.path()).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}
