use std::fs;

use super::*;
use crate::checkout::workspace_root;
use crate::loader::ApiModel;

const TYPES_TOML: &str = r#"
[[types]]
name = "f32"
kind = "primitive"
"#;

const ALPHA_TOML: &str = r#"
[[functions]]
name = "acacia_alpha_read"
returns = "f32"
"#;

const OMEGA_TOML: &str = r#"
[[functions]]
name = "acacia_omega_read"
returns = "f32"
"#;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("acacia-bindgen-api-sources-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, content: &str) {
    fs::write(dir.join(name), content).unwrap();
}

fn stems(descriptors: &[ApiDescriptor]) -> Vec<String> {
    descriptors.iter().map(|d| d.stem.clone()).collect()
}

/// Every generated artifact, concatenated: what `just check bindgen` compares.
fn emitted(model: &ApiModel) -> String {
    let mut parts = vec![
        crate::emit_rust::emit_rust_ffi_types(model),
        crate::emit_rust::emit_rust_ffi_retain(model),
        crate::emit_rust::emit_rust_managed_component_enablement(model),
        crate::emit_c_header::emit_c_header(model),
    ];
    for (path, content) in crate::emit_rust::emit_rust_ffi_modules(model) {
        parts.push(path);
        parts.push(content);
    }
    for files in [
        crate::emit_csharp::emit_csharp_ffi_types(model),
        crate::emit_csharp::emit_csharp_native_methods(model),
        crate::emit_csharp::emit_csharp_managed_component_kinds(model),
    ] {
        for (path, content) in files {
            parts.push(path);
            parts.push(content);
        }
    }
    parts.join("\n")
}

#[test]
fn registry_lists_the_core_catalog() {
    assert_eq!(
        API_SOURCE_DIRS,
        &[
            ("audio", "crates/acacia-audio-ffi/api"),
            ("cloth", "crates/acacia-cloth-ffi/api"),
            ("core", "crates/acacia-bindgen/api"),
            ("environment", "crates/acacia-environment-ffi/api"),
            ("gizmos", "crates/acacia-gizmos-ffi/api"),
            ("http_server", "crates/acacia-http-server-ffi/api"),
            ("lighting2d", "crates/acacia-light2d-ffi/api"),
            ("line", "crates/acacia-rendering3d-ffi/api"),
            ("net", "crates/acacia-net-ffi/api"),
            ("particles2d", "crates/acacia-particles2d-ffi/api"),
            ("particles3d", "crates/acacia-particles3d-ffi/api"),
            ("physics2d", "crates/acacia-physics2d-ffi/api"),
            ("physics3d", "crates/acacia-physics3d-ffi/api"),
            ("render2d", "crates/acacia-rendering2d-ffi/api"),
            ("spline", "crates/acacia-spline-ffi/api"),
            ("terrain", "crates/acacia-terrain3d-ffi/api"),
            ("terrain2d", "crates/acacia-terrain2d-ffi/api"),
            ("tilemap", "crates/acacia-tilemap2d-ffi/api"),
            ("tilemap3d", "crates/acacia-tilemap3d-ffi/api"),
            ("tween", "crates/acacia-tween-ffi/api"),
            ("video", "crates/acacia-video-ffi/api"),
            ("water", "crates/acacia-water-ffi/api"),
        ],
        "the descriptor source registry is the only enumeration of API locations; \
         a domain crate that carries its own bindings is added here"
    );
}

#[test]
fn every_registered_source_dir_holds_descriptors() {
    for dir in registered_source_dirs(&workspace_root()) {
        let descriptors = descriptor_files(&dir)
            .unwrap_or_else(|error| panic!("registered API source {} is unreadable: {error}", dir.display()));
        assert!(
            !descriptors.is_empty(),
            "registered API source {} declares no descriptors",
            dir.display()
        );
    }
}

/// The real catalog, flattened into one directory, emits exactly what the
/// registry composes from its scattered sources. Moving a descriptor into its
/// owning crate is a relocation and nothing else.
#[test]
fn registered_composition_matches_the_flattened_catalog() {
    let root = workspace_root();
    let flat = scratch("flattened-catalog");
    for dir in registered_source_dirs(&root) {
        for path in descriptor_files(&dir).unwrap() {
            let name = path.file_name().expect("descriptor path names a file");
            fs::copy(&path, flat.join(name)).unwrap();
        }
    }

    let composed = ApiModel::load_workspace(&root).unwrap();
    let flattened = ApiModel::load_dir(&flat).unwrap();

    assert_eq!(emitted(&composed), emitted(&flattened));

    for removed in [
        "acacia_audio_reverb_zone_create",
        "acacia_audio_reverb_zone_get",
        "acacia_audio_reverb_zone_set",
        "acacia_audio_reverb_zone_remove",
        "acacia_audio_reverb_zone_list",
    ] {
        assert!(
            !composed.functions.iter().any(|f| f.name == removed),
            "removed FFI export still present: {removed}"
        );
    }
    assert!(
        !composed
            .types
            .iter()
            .any(|t| t.name == "AudioReverbZone" || t.name == "FfiAudioReverbZone"),
        "removed reverb zone FFI type still present"
    );
    for added in [
        "acacia_audio_listener2d_get_zone_layers",
        "acacia_audio_listener2d_set_zone_layers",
        "acacia_audio_listener3d_get_zone_layers",
        "acacia_audio_listener3d_set_zone_layers",
        "acacia_audio_room_get_name",
        "acacia_audio_room_validate",
        "acacia_audio_portal_get_name",
        "acacia_audio_portal_validate",
    ] {
        assert!(
            composed.functions.iter().any(|f| f.name == added),
            "expected Commit 6 FFI export missing: {added}"
        );
    }

    fs::remove_dir_all(&flat).unwrap();
}

#[test]
fn composition_orders_descriptors_by_stem_not_by_source() {
    let first = scratch("order-first");
    let second = scratch("order-second");
    write(&first, "omega.toml", OMEGA_TOML);
    write(&first, "beta.toml", "");
    write(&second, "alpha.toml", ALPHA_TOML);
    write(&second, "types.toml", TYPES_TOML);

    let forward = compose(&[first.clone(), second.clone()]).unwrap();
    let reversed = compose(&[second.clone(), first.clone()]).unwrap();

    assert_eq!(stems(&forward), ["alpha", "beta", "omega", "types"]);
    assert_eq!(forward, reversed);

    fs::remove_dir_all(&first).unwrap();
    fs::remove_dir_all(&second).unwrap();
}

#[test]
fn relocating_a_descriptor_between_sources_keeps_generated_bytes_identical() {
    let central = scratch("relocate-central");
    write(&central, "types.toml", TYPES_TOML);
    write(&central, "alpha.toml", ALPHA_TOML);
    write(&central, "omega.toml", OMEGA_TOML);

    let split_core = scratch("relocate-core");
    let split_domain = scratch("relocate-domain");
    write(&split_core, "types.toml", TYPES_TOML);
    write(&split_core, "omega.toml", OMEGA_TOML);
    write(&split_domain, "alpha.toml", ALPHA_TOML);

    let central_model = ApiModel::load_sources(std::slice::from_ref(&central)).unwrap();
    // The domain source is listed last, and holds the descriptor that sorts
    // first: only the stem may decide the merge position.
    let split_model = ApiModel::load_sources(&[split_core.clone(), split_domain.clone()]).unwrap();

    assert_eq!(
        central_model
            .functions
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>(),
        ["acacia_alpha_read", "acacia_omega_read"]
    );
    assert_eq!(emitted(&central_model), emitted(&split_model));

    fs::remove_dir_all(&central).unwrap();
    fs::remove_dir_all(&split_core).unwrap();
    fs::remove_dir_all(&split_domain).unwrap();
}

#[test]
fn duplicate_descriptor_stem_across_sources_is_rejected() {
    let first = scratch("stem-first");
    let second = scratch("stem-second");
    write(&first, "alpha.toml", ALPHA_TOML);
    write(&second, "alpha.toml", ALPHA_TOML);

    let error = compose(&[first.clone(), second.clone()]).unwrap_err();
    let expected_first = first.join("alpha.toml").display().to_string();
    let expected_second = second.join("alpha.toml").display().to_string();

    assert!(
        matches!(
            &error,
            LoadError::DuplicateDescriptor {
                stem,
                first: found_first,
                second: found_second,
            } if stem == "alpha" && found_first == &expected_first && found_second == &expected_second
        ),
        "duplicate descriptor error must name both sources: {error}"
    );

    fs::remove_dir_all(&first).unwrap();
    fs::remove_dir_all(&second).unwrap();
}

#[test]
fn duplicate_function_across_sources_names_both_sources() {
    let core = scratch("symbol-core");
    let domain = scratch("symbol-domain");
    write(&core, "types.toml", TYPES_TOML);
    write(&core, "alpha.toml", ALPHA_TOML);
    write(&domain, "domain_alpha.toml", ALPHA_TOML);

    let error = ApiModel::load_sources(&[core.clone(), domain.clone()]).unwrap_err();
    let expected_first = core.join("alpha.toml").display().to_string();
    let expected_second = domain.join("domain_alpha.toml").display().to_string();

    assert!(
        matches!(
            &error,
            LoadError::DuplicateFunction {
                name,
                first: found_first,
                second: found_second,
            } if name == "acacia_alpha_read"
                && found_first == &expected_first
                && found_second == &expected_second
        ),
        "duplicate symbol error must name both sources: {error}"
    );

    fs::remove_dir_all(&core).unwrap();
    fs::remove_dir_all(&domain).unwrap();
}

#[test]
fn missing_source_dir_names_the_path() {
    let missing = std::env::temp_dir().join(format!("acacia-bindgen-api-sources-{}-absent", std::process::id()));
    let _ = fs::remove_dir_all(&missing);

    let error = compose(std::slice::from_ref(&missing)).unwrap_err();
    let expected = missing.display().to_string();

    assert!(
        matches!(
            &error,
            LoadError::IO { path, source }
                if path == &expected && source.kind() == std::io::ErrorKind::NotFound
        ),
        "unreadable source must name its directory: {error}"
    );
}
