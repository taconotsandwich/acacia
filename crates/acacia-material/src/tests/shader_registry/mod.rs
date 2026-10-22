use super::*;
use acacia_shader::validate_variant_set;

fn defines(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_string()).collect()
}

fn define_sets_of(set: &ShaderVariantSet) -> Vec<BTreeSet<&str>> {
    set.define_sets
        .iter()
        .map(|d| d.iter().copied().collect())
        .collect()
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
        assert!(
            roots.insert(set.root_path),
            "duplicate root path {}",
            set.root_path
        );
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
        PbrMaterial::lighting_shader_source_with_defines(&defines(&["HAS_IBL"])),
        compose(&PBR_DEFERRED_LIGHTING, &defines(&["HAS_IBL"]))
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

    // lit/pipeline.rs `LitPipelineRes::new`
    assert_eq!(
        define_sets_of(&LIT_FORWARD),
        as_sets(&[
            &[],
            &["FORWARD_PLUS"],
            &["LOD_CROSSFADE"],
            &["FORWARD_PLUS", "LOD_CROSSFADE"],
            &["STORAGE_INSTANCES"],
            &["FORWARD_PLUS", "STORAGE_INSTANCES"],
            &["BINDLESS", "GPU_DRIVEN_INSTANCING"],
        ])
    );
    // unlit/pipeline.rs `UnlitPipelineRes::new`
    assert_eq!(
        define_sets_of(&UNLIT_FORWARD),
        as_sets(&[
            &[],
            &["STORAGE_INSTANCES"],
            &["GPU_DRIVEN_INSTANCING"],
            &["BINDLESS", "GPU_DRIVEN_INSTANCING"],
        ])
    );
    // pbr/pipeline.rs `PbrPipelineRes::new`
    assert_eq!(
        define_sets_of(&PBR_GBUFFER),
        as_sets(&[&[], &["LOD_CROSSFADE"], &["STORAGE_INSTANCES"]])
    );
    // pbr/deferred.rs `DeferredLightingPipelineRes::new`
    assert_eq!(
        define_sets_of(&PBR_DEFERRED_LIGHTING),
        as_sets(&[
            &[],
            &["HAS_IBL"],
            &["HAS_SHADOWS"],
            &["HAS_IBL", "HAS_SHADOWS"]
        ])
    );
    // stylized/pipeline.rs `StylizedPipelineRes::new`
    assert_eq!(
        define_sets_of(&STYLIZED_FORWARD),
        as_sets(&[&[], &["LOD_CROSSFADE"]])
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
        ) {
            continue;
        }
        if set.name.starts_with("shadow_depth") {
            assert_eq!(define_sets_of(set), as_sets(&[&[], &["STORAGE_INSTANCES"]]));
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
