//! The deferred lighting pass and forward PBR shade through the one
//! `shaders/pbr/shading` include.

use acacia_material::shader_registry::{PBR_DEFERRED_LIGHTING, PBR_GBUFFER};

use super::*;

mod terrain;

const SHADING_DIR: &str = "shaders/pbr/shading/";

/// The functions both paths light their surfaces with, a Hair surface's
/// strands and an Eye's iris normal among them.
const SHADING_FUNCTIONS: [&str; 7] = [
    "shade_indirect",
    "shade_direct",
    "shade_light",
    "shadow_visibility",
    "hair_bsdf",
    "surface_diffuse_normal",
    "thin_transmittance",
];

/// Push every function `block` calls, at any nesting depth.
fn push_calls(block: &naga::Block, calls: &mut Vec<naga::Handle<naga::Function>>) {
    for statement in block.iter() {
        match statement {
            naga::Statement::Call { function, .. } => calls.push(*function),
            naga::Statement::Block(inner) => push_calls(inner, calls),
            naga::Statement::If { accept, reject, .. } => {
                push_calls(accept, calls);
                push_calls(reject, calls);
            }
            naga::Statement::Switch { cases, .. } => {
                for case in cases {
                    push_calls(&case.body, calls);
                }
            }
            naga::Statement::Loop {
                body, continuing, ..
            } => {
                push_calls(body, calls);
                push_calls(continuing, calls);
            }
            _ => {}
        }
    }
}

/// Names of the functions the entry point `entry` reaches through calls.
fn reached_functions(wgsl: &str, entry: &str) -> BTreeSet<String> {
    let module = naga::front::wgsl::parse_str(wgsl).expect("validated variant parses");
    let entry_point = module
        .entry_points
        .iter()
        .find(|entry_point| entry_point.name == entry)
        .unwrap_or_else(|| panic!("no entry point {entry}"));
    let mut pending = Vec::new();
    push_calls(&entry_point.function.body, &mut pending);
    let mut reached = BTreeSet::new();
    while let Some(handle) = pending.pop() {
        let function = &module.functions[handle];
        if reached.insert(function.name.clone().unwrap_or_default()) {
            push_calls(&function.body, &mut pending);
        }
    }
    reached
}

/// The paths of the shading includes `set` registers.
fn shading_includes(set: &ShaderVariantSet) -> Vec<&'static str> {
    set.includes
        .iter()
        .map(|(path, _)| *path)
        .filter(|path| path.starts_with(SHADING_DIR))
        .collect()
}

#[test]
fn deferred_and_forward_pbr_shade_through_one_include() {
    let shared = shading_includes(&PBR_DEFERRED_LIGHTING);
    assert!(
        !shared.is_empty(),
        "the deferred pass registers no {SHADING_DIR} include"
    );
    assert_eq!(
        shading_includes(&PBR_GBUFFER),
        shared,
        "forward PBR registers the deferred pass's shading includes"
    );

    for (set, entries) in [
        (&PBR_DEFERRED_LIGHTING, &["fs_main"][..]),
        (&PBR_GBUFFER, &["fs_forward_main", "fs_transmissive"][..]),
    ] {
        for variant in validate_variant_set(set).unwrap_or_else(|e| panic!("{e}")) {
            for entry in entries {
                let reached = reached_functions(&variant.wgsl, entry);
                for name in SHADING_FUNCTIONS {
                    assert!(
                        reached.contains(name),
                        "{} {:?} {entry} does not reach {name}: {reached:?}",
                        set.name,
                        variant.defines
                    );
                }
            }
        }
    }
}

#[test]
fn thin_profile_fragment_resources_stay_within_limits() {
    let mut profile_entries = 0;
    let mut footprints = std::collections::BTreeMap::new();
    for set in [&PBR_GBUFFER, &PBR_DEFERRED_LIGHTING] {
        for variant in validate_variant_set(set).unwrap() {
            let module = naga::front::wgsl::parse_str(&variant.wgsl).unwrap();
            let info = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap();
            let mut layout = naga::proc::Layouter::default();
            layout.update(module.to_ctx()).unwrap();
            let shadowed = variant.defines.iter().any(|d| d == "HAS_SHADOWS");
            for (index, entry) in module.entry_points.iter().enumerate() {
                if entry.stage != naga::ShaderStage::Fragment {
                    continue;
                }
                let mut counts = [0_usize; 4]; // sampled images, samplers, storage, uniform
                let mut uses_profiles = false;
                for (handle, global) in module.global_variables.iter() {
                    if info.get_entry_point(index)[handle].is_empty() {
                        continue;
                    }
                    let Some(binding) = &global.binding else {
                        continue;
                    };
                    assert!(binding.group < 4, "the existing four-group contract");
                    match global.space {
                        naga::AddressSpace::Uniform => counts[3] += 1,
                        naga::AddressSpace::Storage { .. } => counts[2] += 1,
                        naga::AddressSpace::Handle => match module.types[global.ty].inner {
                            naga::TypeInner::Image { class, .. } => {
                                assert!(!matches!(class, naga::ImageClass::Storage { .. }));
                                counts[0] += 1;
                            }
                            naga::TypeInner::Sampler { .. } => counts[1] += 1,
                            _ => panic!("unexpected resource in portable PBR closure"),
                        },
                        _ => {}
                    }
                    if binding.group == 1 && binding.binding == 23 {
                        assert_eq!(global.space, naga::AddressSpace::Uniform);
                        assert_eq!(layout[global.ty].size, 768);
                        uses_profiles = true;
                    }
                }
                assert!(
                    counts[1] <= 16 && counts[2] <= 4 && counts[3] <= 12,
                    "{} {:?} {} all-group footprint{counts:?}",
                    set.name,
                    variant.defines,
                    entry.name
                );
                let image_limit = if !shadowed || set.name == PBR_DEFERRED_LIGHTING.name {
                    16
                } else {
                    32
                };
                assert!(
                    counts[0] <= image_limit,
                    "{} {:?} {} sampled images{counts:?}",
                    set.name,
                    variant.defines,
                    entry.name
                );
                if uses_profiles {
                    profile_entries += 1;
                    footprints
                        .entry((entry.name.clone(), shadowed))
                        .and_modify(|old: &mut [usize; 4]| {
                            for c in 0..4 {
                                old[c] = old[c].max(counts[c]);
                            }
                        })
                        .or_insert(counts);
                } else {
                    assert!(
                        set.name == PBR_GBUFFER.name
                            && matches!(entry.name.as_str(), "fs_main" | "fs_depth_normal"),
                        "only geometry/depth-normal fragments omit profiles: {} {:?} {}",
                        set.name,
                        variant.defines,
                        entry.name
                    );
                }
            }
        }
    }
    assert_eq!(
        profile_entries,
        2 * PBR_GBUFFER.define_sets.len() + PBR_DEFERRED_LIGHTING.define_sets.len()
    );
    assert_eq!(
        footprints.len(),
        6,
        "each forward/transmissive/deferred shadow variant was reflected"
    );
    eprintln!("thin actual fragment profile entries{profile_entries};all-group [images,samplers,storage,uniform] maxima{footprints:?}");
}
