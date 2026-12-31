use super::*;
use acacia_shader::validate_variant_set;

fn defines(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_string()).collect()
}

fn define_sets_of(set: &ShaderVariantSet) -> Vec<BTreeSet<&str>> {
    set.define_sets.iter().map(|d| d.iter().copied().collect()).collect()
}

/// Every registered variant of every set composes and fully
/// naga-validates through the shared AOT harness.
#[test]
fn every_registered_variant_validates() {
    for set in SHADER_VARIANT_SETS {
        let variants = validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            variants.len(),
            set.define_sets.len(),
            "{}: one composed variant per registered define set",
            set.name
        );
    }
}

/// Set names and root paths must be unique, and define sets unique
/// within each set (a duplicate would stage the same variant twice).
#[test]
fn registry_entries_are_unique() {
    let mut names = std::collections::BTreeSet::new();
    let mut roots = std::collections::BTreeSet::new();
    for set in SHADER_VARIANT_SETS {
        assert!(names.insert(set.name), "duplicate set name {}", set.name);
        assert!(roots.insert(set.root_path), "duplicate root path {}", set.root_path);
        let unique: std::collections::BTreeSet<_> = define_sets_of(set).into_iter().collect();
        assert_eq!(
            unique.len(),
            set.define_sets.len(),
            "{}: duplicate define set",
            set.name
        );
    }
}

/// The public runtime composition helpers must produce byte-identical
/// WGSL to the registry entry they are declared to delegate to.
#[test]
fn runtime_helpers_compose_from_the_registry() {
    use crate::lit::LitMaterial;
    use crate::pbr::PbrMaterial;
    use crate::stylized::StylizedMaterial;
    use crate::unlit::UnlitMaterial;

    let crossfade = defines(&["LOD_CROSSFADE"]);
    assert_eq!(
        LitMaterial::shader_source_with_defines(&crossfade),
        compose(&LIT_FORWARD, &crossfade)
    );
    let gpu_driven = defines(&["GPU_DRIVEN_INSTANCING"]);
    assert_eq!(
        UnlitMaterial::shader_source_with_defines(&gpu_driven),
        compose(&UNLIT_FORWARD, &gpu_driven)
    );
    assert_eq!(
        PbrMaterial::gbuffer_shader_source_with_defines(&crossfade),
        compose(&PBR_GBUFFER, &crossfade)
    );
    assert_eq!(
        PbrMaterial::lighting_shader_source_with_defines(&defines(&["HAS_SHADOWS"])),
        compose(&PBR_DEFERRED_LIGHTING, &defines(&["HAS_SHADOWS"]))
    );
    assert_eq!(
        StylizedMaterial::shader_source_with_defines(&crossfade),
        compose(&STYLIZED_FORWARD, &crossfade)
    );
}

/// The registered define sets mirror the pipeline constructors' requests
/// (the call sites listed in the module docs). A new define at a call
/// site must be registered here — and vice versa.
#[test]
fn registered_define_sets_mirror_pipeline_call_sites() {
    fn as_sets<'a>(sets: &[&'a [&'a str]]) -> Vec<BTreeSet<&'a str>> {
        sets.iter().map(|d| d.iter().copied().collect()).collect()
    }

    fn with_cookies_and_reflections(sets: Vec<BTreeSet<&str>>) -> Vec<BTreeSet<&str>> {
        let mut all = sets.clone();
        for mut set in sets.clone() {
            set.insert("HAS_SSR");
            all.push(set);
        }
        for mut set in sets.clone() {
            set.insert("HAS_COOKIES");
            all.push(set);
        }
        for mut set in sets {
            set.insert("HAS_COOKIES");
            set.insert("HAS_SSR");
            all.push(set);
        }
        all
    }

    // lit/pipeline.rs `LitPipelineRes::new`
    assert_eq!(
        define_sets_of(&LIT_FORWARD),
        as_sets(&[&[], &["LOD_CROSSFADE"], &["BINDLESS", "GPU_DRIVEN_INSTANCING"],])
    );
    // unlit/pipeline.rs `UnlitPipelineRes::new`
    assert_eq!(
        define_sets_of(&UNLIT_FORWARD),
        as_sets(&[&[], &["GPU_DRIVEN_INSTANCING"], &["BINDLESS", "GPU_DRIVEN_INSTANCING"],])
    );
    // pbr/pipeline.rs `PbrPipelineRes::new`
    assert_eq!(
        define_sets_of(&PBR_GBUFFER),
        with_cookies_and_reflections(as_sets(&[
            &[],
            &["LOD_CROSSFADE"],
            &["HAS_SHADOWS"],
            &["HAS_SHADOWS", "LOD_CROSSFADE"],
            &["ALPHA_TO_COVERAGE"],
            &["ALPHA_TO_COVERAGE", "LOD_CROSSFADE"],
            &["ALPHA_TO_COVERAGE", "HAS_SHADOWS"],
            &["ALPHA_TO_COVERAGE", "HAS_SHADOWS", "LOD_CROSSFADE"],
        ]))
    );
    // pbr/deferred.rs `DeferredLightingPipelineRes::new`
    assert_eq!(
        define_sets_of(&PBR_DEFERRED_LIGHTING),
        with_cookies_and_reflections(as_sets(&[
            &[],
            &["HAS_SHADOWS"],
            &["HAS_SSS_SPLIT"],
            &["HAS_SHADOWS", "HAS_SSS_SPLIT"]
        ]))
    );
    // stylized/pipeline.rs `StylizedPipelineRes::new`
    assert_eq!(define_sets_of(&STYLIZED_FORWARD), as_sets(&[&[], &["LOD_CROSSFADE"]]));
    assert_eq!(define_sets_of(&OBJECT_MOTION), as_sets(&[&[], &["RIGID_INSTANCING"]]));
    // subsurface.rs `AcaciaSubsurfaceFeature`: a multisampled scene reads its samples.
    assert_eq!(define_sets_of(&SUBSURFACE), as_sets(&[&[], &["MULTISAMPLED"]]));
    // decal_feature/codec.rs `build`: encode or decode, single or multisampled.
    assert_eq!(
        define_sets_of(&DECAL_CODEC),
        as_sets(&[&[], &["DECODE"], &["MULTISAMPLED"], &["DECODE", "MULTISAMPLED"]])
    );
    // opaque_batches/compact.rs `CachedCompactPipeline::get_or_build`: plain compaction, Hi-Z phase 1 and phase 2.
    assert_eq!(
        define_sets_of(&OPAQUE_COMPACT),
        as_sets(&[&[], &["HIZ_OCCLUSION", "HIZ_PHASE1"], &["HIZ_OCCLUSION", "HIZ_PHASE2"]])
    );
    // transparent_cull_sort.wgsl: write pass vs COMPACT_READ pass.
    assert_eq!(
        define_sets_of(&TRANSPARENT_CULL_SORT),
        as_sets(&[&[], &["COMPACT_READ"]])
    );
    // Every other module is compiled exactly once, with no defines.
    for set in SHADER_VARIANT_SETS {
        if matches!(
            set.name,
            "lit_forward"
                | "unlit_forward"
                | "pbr_gbuffer"
                | "pbr_deferred_lighting"
                | "stylized_forward"
                | "object_motion"
                | "subsurface"
                | "decal_codec"
                | "opaque_compact"
                | "transparent_cull_sort"
        ) {
            continue;
        }
        assert_eq!(
            define_sets_of(set),
            as_sets(&[&[]]),
            "{}: static modules register exactly the empty define set",
            set.name
        );
    }
}

fn relative_slash_path(root: &std::path::Path, path: &std::path::Path) -> String {
    path.strip_prefix(root)
        .expect("path under workspace root")
        .components()
        .map(|c| c.as_os_str().to_str().expect("UTF-8 shader path"))
        .collect::<Vec<_>>()
        .join("/")
}

fn collect_wgsl_files(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<String>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.expect("read shader directory entry");
        let path = entry.path();
        let file_type = entry.file_type().expect("shader entry file type");
        if file_type.is_dir() {
            let name = entry.file_name();
            if name == "target" || name == "caches" {
                continue;
            }
            let rel = relative_slash_path(root, &path);
            if matches!(
                rel.as_str(),
                "crates/acacia-cli/tests/fixtures/backend-conformance/builds"
                    | "crates/acacia-editor-app/builds"
                    | "crates/acacia-launcher-app/builds"
            ) {
                continue;
            }
            collect_wgsl_files(root, &path, out);
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "wgsl") {
            out.push(relative_slash_path(root, &path));
        }
    }
}

/// The camera uniform block has one WGSL declaration, the public
/// `@acacia/render/camera.wgsl` module. Every engine pass and the project
/// surface ABI import it, so no pass can drift from the buffer layout
/// `CameraUniforms` uploads.
///
/// Walks `shaders/` and `crates/` directly so the check works both in a git
/// checkout and in a plain source copy, skipping `target/`, `caches/`, and
/// ignored local `builds/` outputs.
#[test]
fn camera_uniform_block_is_declared_once() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.canonicalize().expect("workspace root");
    let mut wgsl_files = Vec::new();
    for subdir in ["shaders", "crates"] {
        collect_wgsl_files(&root, &root.join(subdir), &mut wgsl_files);
    }
    wgsl_files.sort();
    let declarations: Vec<String> = wgsl_files
        .into_iter()
        .filter(|path| {
            std::fs::read_to_string(root.join(path)).is_ok_and(|source| {
                source.lines().any(|line| {
                    line.trim_start().strip_prefix("struct ").is_some_and(|rest| {
                        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                        name.ends_with("CameraUniforms")
                    })
                })
            })
        })
        .collect();
    assert_eq!(declarations, ["shaders/public/render/camera.wgsl"]);
}
