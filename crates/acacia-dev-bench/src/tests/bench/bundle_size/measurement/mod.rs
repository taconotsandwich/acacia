use std::collections::BTreeSet;
use std::sync::Arc;

use super::*;

#[test]
fn regular_files_are_sorted_and_exclude_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Game.app");
    fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
    fs::create_dir_all(bundle.join("Contents/Resources/data")).unwrap();
    fs::write(bundle.join("Contents/MacOS/Game"), vec![0u8; 1000]).unwrap();
    fs::write(bundle.join("Contents/Info.plist"), vec![0u8; 300]).unwrap();
    fs::write(
        bundle.join("Contents/Resources/data/pack.bin"),
        vec![0u8; 77],
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        bundle.join("Contents/MacOS/Game"),
        bundle.join("Contents/MacOS/GameLink"),
    )
    .unwrap();
    let files = regular_files(&bundle).unwrap();
    assert_eq!(
        files
            .iter()
            .map(|file| (&file.relative_path, file.bytes))
            .collect::<Vec<_>>(),
        [
            (&PathBuf::from("Contents/Info.plist"), 300),
            (&PathBuf::from("Contents/MacOS/Game"), 1000),
            (&PathBuf::from("Contents/Resources/data/pack.bin"), 77),
        ]
    );
    assert_eq!(files.iter().map(|file| file.bytes).sum::<u64>(), 1377);
    validate_rust_only_bundle(&files).unwrap();

    let external = vec![BundleFile {
        relative_path: PathBuf::from("Contents/Resources/scripts/plugin.dylib"),
        bytes: 10,
    }];
    assert!(validate_rust_only_bundle(&external).is_err());
}

#[test]
fn decoded_shader_library_requires_one_metal_artifact_per_variant() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shaders.acsl");
    let encoded = encoded_shader_library(
        acacia_rhi::BackendId::METAL,
        acacia_rhi::ArtifactFormatId::METAL_LIBRARY,
    );
    fs::write(&path, &encoded).unwrap();
    let measured = measure_shader_library(&path).unwrap();
    assert_eq!(measured.bytes, encoded.len() as u64);
    assert_eq!(measured.variants, 1);

    fs::write(&path, b"short").unwrap();
    assert!(measure_shader_library(&path).is_err());
    let mut wrong_magic = encoded;
    wrong_magic[0..4].copy_from_slice(b"NOPE");
    fs::write(&path, wrong_magic).unwrap();
    assert!(measure_shader_library(&path).is_err());

    let wgpu = encoded_shader_library(
        acacia_rhi::BackendId::WGPU,
        acacia_rhi::ArtifactFormatId::WGPU_WGSL,
    );
    fs::write(&path, wgpu).unwrap();
    assert!(measure_shader_library(&path).is_err());
}

#[test]
fn reports_preserve_every_exact_byte_value() {
    let dir = tempfile::tempdir().unwrap();
    let files = vec![
        BundleFile {
            relative_path: PathBuf::from("Contents/Info.plist"),
            bytes: 301,
        },
        BundleFile {
            relative_path: PathBuf::from("Contents/MacOS/Game"),
            bytes: 1001,
        },
    ];
    let shader = ShaderLibraryMeasurement {
        path: dir.path().join("shaders.acsl"),
        bytes: 777,
        variants: 11,
    };
    let (summary, inventory) =
        write_measurement_reports(dir.path(), 1302, 1001, &files, &shader).unwrap();
    assert_eq!(
        fs::read_to_string(summary).unwrap(),
        "metric\tvalue\n\
         total-bytes\t1302\n\
         exe-bytes\t1001\n\
         shader-library-bytes\t777\n\
         shader-variants\t11\n"
    );
    assert_eq!(
        fs::read_to_string(inventory).unwrap(),
        "path\tbytes\n\
         Contents/Info.plist\t301\n\
         Contents/MacOS/Game\t1001\n"
    );
}

#[test]
fn feature_proof_requires_one_metal_2d_rust_graph() {
    let exact = "\
acacia-rhi-metal v0.1.0\n\
acacia-render2d v0.1.0\n\
acacia-script-rs v0.1.0\n\
acacia-runtime feature \"native-plugin-embedded\"\n\
acacia-dylib feature \"host-symbol\"\n\
acacia-ecs feature \"dimension-2d\"\n\
acacia-runtime feature \"tracing-max-off\"\n";
    validate_feature_tree(exact).unwrap();
    assert!(
        validate_feature_tree(&exact.replace("acacia-rhi-metal v0.1.0", "acacia-rhi-wgpu v0.1.0"))
            .is_err()
    );
    assert!(
        validate_feature_tree(
            &exact.replace("acacia-runtime feature \"native-plugin-embedded\"\n", "")
        )
        .is_err()
    );
    assert!(
        validate_feature_tree(&exact.replace("acacia-dylib feature \"host-symbol\"\n", ""))
            .is_err()
    );
    assert!(validate_feature_tree(&format!("{exact}libloading v0.8.9\n")).is_err());
    assert!(validate_feature_tree(&format!("{exact}png v0.18.1\n")).is_err());
    assert!(
        validate_feature_tree(&format!("{exact}acacia-winit feature \"frame-capture\"\n")).is_err()
    );
    assert!(
        validate_feature_tree(&format!("{exact}acacia-runtime feature \"hot-reload\"\n")).is_err()
    );
    assert!(
        validate_feature_tree(&format!(
            "{exact}acacia-runtime feature \"native-plugin-dylib\"\n"
        ))
        .is_err()
    );
    assert!(
        validate_feature_tree(&format!(
            "{exact}acacia-app feature \"native-plugin-dylib\"\n"
        ))
        .is_err()
    );
    assert!(validate_feature_tree(&format!("{exact}acacia-dylib feature \"loader\"\n")).is_err());
    assert!(
        validate_feature_tree(&format!("{exact}acacia-dylib feature \"hot-reload\"\n")).is_err()
    );
    assert!(
        validate_feature_tree(&format!("{exact}acacia-ecs feature \"dimension-3d\"\n")).is_err()
    );
    assert!(validate_feature_tree(&format!("{exact}toml_edit v0.24.0\n")).is_err());
    assert!(validate_feature_tree(&format!("{exact}acacia-node feature \"authoring\"\n")).is_err());
    assert!(validate_feature_tree(&format!("{exact}ash v0.38.0\n")).is_err());
    assert!(validate_feature_tree(&format!("{exact}tokio v1.53.1\n")).is_err());
    assert!(
        validate_feature_tree(&format!(
            "{exact}acacia-runtime feature \"submit-validation\"\n"
        ))
        .is_err()
    );
    assert!(
        validate_feature_tree(&format!(
            "{exact}acacia-runtime feature \"async-loading\"\n"
        ))
        .is_err()
    );
    assert!(
        validate_feature_tree(&format!("{exact}acacia-loader feature \"async-loading\"\n"))
            .is_err()
    );
    assert!(validate_feature_tree(&format!("{exact}acacia-editor v0.1.0\n")).is_err());
    validate_feature_tree(&format!(
        "{exact}\u{251c}\u{2500}\u{2500} foldhash v0.2.0\n\
         \u{2502}   \u{2514}\u{2500}\u{2500} rustc-hash v2.1.1\n\
         \u{251c}\u{2500}\u{2500} not_serde_json v1.0.0\n"
    ))
    .expect("substring lookalikes are not forbidden crates");
    assert!(
        validate_feature_tree(&format!("{exact}\u{2514}\u{2500}\u{2500} ash v0.38.0\n")).is_err()
    );
    assert!(
        validate_feature_tree(&format!("{exact}acacia-gpu feature \"editor-backend\"\n")).is_err()
    );
}

#[test]
fn generated_profile_must_be_z_with_default_unwind() {
    validate_runtime_host_manifest("[profile.release]\nopt-level = \"z\"\npanic = \"unwind\"\n")
        .unwrap();
    assert!(
        validate_runtime_host_manifest(
            "[profile.release]\nopt-level = \"s\"\npanic = \"unwind\"\n"
        )
        .is_err()
    );
    assert!(validate_runtime_host_manifest("[profile.release]\nopt-level = \"z\"\n").is_err());
    assert!(
        validate_runtime_host_manifest("[profile.release]\nopt-level = \"z\"\npanic = \"abort\"\n")
            .is_err()
    );
    assert!(
        validate_runtime_host_manifest(
            "[profile.release]\nopt-level = \"z\"\npanic = \"unwind\"\n\
         [profile.release.package.acacia-ecs]\nopt-level = 3\n"
        )
        .is_err()
    );
}

#[test]
fn app_bundle_discovery_requires_exactly_one_result() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("builds/a/metal-2d-rust-z.app");
    fs::create_dir_all(&first).unwrap();
    assert_eq!(
        find_app_bundle(&dir.path().join("builds"), PROJECT_NAME).unwrap(),
        first
    );
    let second = dir.path().join("builds/b/metal-2d-rust-z.app");
    fs::create_dir_all(second).unwrap();
    assert!(find_app_bundle(&dir.path().join("builds"), PROJECT_NAME).is_err());
}

/// A one variant library carrying a single backend artifact, built through the
/// real encoder so the container it produces is whatever `ShaderLibrary::decode`
/// currently reads. Nothing here restates the container layout, so a change to
/// the format cannot leave this fixture behind.
fn encoded_shader_library(
    backend: acacia_rhi::BackendId,
    format: acacia_rhi::ArtifactFormatId,
) -> Vec<u8> {
    let descriptor = acacia_rhi::ShaderDescriptor {
        label: Some("fixture".to_string()),
        package_digest: [1; 32],
        artifact_digest: [2; 32],
        interface_digest: [3; 32],
        artifact: acacia_rhi::ShaderArtifact {
            backend,
            format,
            payload: Arc::from(*b"MTLB fixture"),
            backend_abi: Arc::from(*b"abi"),
        },
    };
    let entry = acacia_gpu::ShaderEntryPoint {
        stage: acacia_rhi::ShaderStage::Vertex,
        name: "vs_main".to_string(),
        id: acacia_rhi::ShaderEntryPointId::new(1, 1).expect("entry point IDs are non-zero"),
    };
    let package = acacia_gpu::ShaderArtifactPackage::new(vec![descriptor], vec![entry], Vec::new())
        .expect("one artifact and one entry point make a valid package");
    acacia_shader::ShaderLibrary::from_packages([(
        acacia_shader::VariantKey::new("fixture", BTreeSet::new()),
        package,
    )])
    .expect("a single variant never collides")
    .encode()
    .expect("a single small variant always encodes")
}
