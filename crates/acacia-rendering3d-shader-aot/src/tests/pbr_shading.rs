//! The deferred lighting pass and forward PBR shade through the one
//! `shaders/pbr/shading` include.

use acacia_material::LightingVariant;
use acacia_material::shader_registry::{PBR_DEFERRED_LIGHTING, PBR_GBUFFER};
use acacia_shader::{ShaderVariantSet, validate_variant_set};

use acacia_shader_test_support::reachability::{SHADING_FUNCTIONS, reached_functions};

const SHADING_DIR: &str = "shaders/pbr/shading/";

type PbrEntryKey = (&'static str, &'static str, bool, bool, bool);

/// Derives every `(set_name, entry_name, shadowed, cookies, reflections)` tuple
/// that `LightingVariant::choose` can select on an adapter with `texture_limit`
/// sampled textures per fragment stage.
fn selectable_pbr_entries(texture_limit: u32) -> std::collections::BTreeSet<PbrEntryKey> {
    let mut selected = std::collections::BTreeSet::new();
    let passes = [
        (PBR_DEFERRED_LIGHTING.name, "fs_main", 6_u32, false),
        (PBR_GBUFFER.name, "fs_forward_main", 10_u32, false),
        (PBR_GBUFFER.name, "fs_transmissive", 11_u32, true),
    ];
    for (set_name, entry_name, other_textures, transmissive) in passes {
        for shadow_maps_supported in [false, true] {
            for cookies_active in [false, true] {
                for opaque_reflections in [false, true] {
                    if transmissive && opaque_reflections {
                        continue;
                    }
                    let variant = LightingVariant::choose(
                        shadow_maps_supported,
                        texture_limit,
                        other_textures,
                        opaque_reflections,
                        cookies_active,
                    );
                    let shadowed = matches!(
                        variant,
                        LightingVariant::Shadowed
                            | LightingVariant::ShadowedReflections
                            | LightingVariant::ShadowedCookies
                            | LightingVariant::ShadowedCookiesReflections
                    );
                    let cookies = matches!(
                        variant,
                        LightingVariant::UnshadowedCookies
                            | LightingVariant::UnshadowedCookiesReflections
                            | LightingVariant::ShadowedCookies
                            | LightingVariant::ShadowedCookiesReflections
                    );
                    let reflections = matches!(
                        variant,
                        LightingVariant::UnshadowedReflections
                            | LightingVariant::UnshadowedCookiesReflections
                            | LightingVariant::ShadowedReflections
                            | LightingVariant::ShadowedCookiesReflections
                    );
                    selected.insert((set_name, entry_name, shadowed, cookies, reflections));
                }
            }
        }
    }
    selected
}

fn assert_cookie_high_limit_entries_unreachable_at_16(
    selectable_16: &std::collections::BTreeSet<PbrEntryKey>,
    selectable_32: &std::collections::BTreeSet<PbrEntryKey>,
) {
    let high_limit_cookie_entries = [
        (PBR_DEFERRED_LIGHTING.name, "fs_main", true, true, true),
        (PBR_GBUFFER.name, "fs_forward_main", false, true, true),
        (PBR_GBUFFER.name, "fs_transmissive", false, true, false),
    ];
    for key in high_limit_cookie_entries {
        assert!(
            !selectable_16.contains(&key),
            "17-image cookie entry must never be selectable at limit 16: {key:?}"
        );
        assert!(
            selectable_32.contains(&key),
            "17-image cookie entry must be selectable at limit 32: {key:?}"
        );
    }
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
    let selectable_16 = selectable_pbr_entries(16);
    let selectable_32 = selectable_pbr_entries(32);
    assert_cookie_high_limit_entries_unreachable_at_16(&selectable_16, &selectable_32);
    let mut profile_entries = 0;
    let mut footprints = std::collections::BTreeMap::new();
    for set in [&PBR_GBUFFER, &PBR_DEFERRED_LIGHTING] {
        for variant in validate_variant_set(set).unwrap() {
            let module = naga::front::wgsl::parse_str(&variant.wgsl).unwrap();
            let info =
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                    .validate(&module)
                    .unwrap();
            let mut layout = naga::proc::Layouter::default();
            layout.update(module.to_ctx()).unwrap();
            let shadowed = variant.defines.iter().any(|d| d == "HAS_SHADOWS");
            let cookies = variant.defines.iter().any(|d| d == "HAS_COOKIES");
            let reflections = variant.defines.iter().any(|d| d == "HAS_SSR");
            for (index, entry) in module.entry_points.iter().enumerate() {
                if entry.stage != naga::ShaderStage::Fragment {
                    continue;
                }
                // SSR modules are selected only for opaque shading. The
                // transmissive entry uses its own variant without SSR.
                if entry.name == "fs_transmissive" && variant.defines.contains("HAS_SSR") {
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
                if !cookies {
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
                } else {
                    let key = (set.name, entry.name.as_str(), shadowed, true, reflections);
                    let gbuffer_non_lit =
                        set.name == PBR_GBUFFER.name && matches!(entry.name.as_str(), "fs_main" | "fs_depth_normal");
                    let image_limit = if gbuffer_non_lit || selectable_16.contains(&key) {
                        16
                    } else {
                        assert!(
                            selectable_32.contains(&key),
                            "cookie entry not selectable at 16 or 32: {key:?}"
                        );
                        32
                    };
                    assert!(
                        counts[0] <= image_limit,
                        "{} {:?} {} sampled images{counts:?}",
                        set.name,
                        variant.defines,
                        entry.name
                    );
                }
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
                        set.name == PBR_GBUFFER.name && matches!(entry.name.as_str(), "fs_main" | "fs_depth_normal"),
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
        2 * PBR_GBUFFER.define_sets.len()
            - PBR_GBUFFER
                .define_sets
                .iter()
                .filter(|defines| defines.contains(&"HAS_SSR"))
                .count()
            + PBR_DEFERRED_LIGHTING.define_sets.len()
    );
    eprintln!(
        "thin actual fragment profile entries{profile_entries};all-group [images,samplers,storage,uniform] maxima{footprints:?}"
    );
}

#[test]
fn pbr_selected_entries_fit_their_lighting_variant_budget() {
    let selectable_16 = selectable_pbr_entries(16);
    let selectable_32 = selectable_pbr_entries(32);
    assert_cookie_high_limit_entries_unreachable_at_16(&selectable_16, &selectable_32);
    let mut entries = 0;
    for (set, names) in [
        (&PBR_GBUFFER, &["fs_forward_main", "fs_transmissive"][..]),
        (&PBR_DEFERRED_LIGHTING, &["fs_main"][..]),
    ] {
        for variant in validate_variant_set(set).unwrap_or_else(|e| panic!("{e}")) {
            let module = naga::front::wgsl::parse_str(&variant.wgsl).unwrap();
            let info =
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                    .validate(&module)
                    .unwrap();
            for name in names {
                let reflections = variant.defines.contains("HAS_SSR");
                // These modules are requested only for opaque pipelines.
                if reflections && *name == "fs_transmissive" {
                    continue;
                }
                let (index, _) = module
                    .entry_points
                    .iter()
                    .enumerate()
                    .find(|(_, entry)| entry.name == *name)
                    .unwrap();
                let mut counts = [0_u32; 4];
                let mut lighting = [0_u32; 4];
                let mut lighting_images_used = Vec::new();
                for (handle, global) in module.global_variables.iter() {
                    let Some(binding) = &global.binding else {
                        continue;
                    };
                    if info.get_entry_point(index)[handle].is_empty() {
                        continue;
                    }
                    let kind = match (&module.types[global.ty].inner, global.space) {
                        (
                            naga::TypeInner::Image {
                                class: naga::ImageClass::Storage { .. },
                                ..
                            },
                            _,
                        ) => panic!("unexpected PBR storage image"),
                        (naga::TypeInner::Image { .. }, _) => 0,
                        (naga::TypeInner::Sampler { .. }, _) => 1,
                        (_, naga::AddressSpace::Storage { .. }) => 2,
                        (_, naga::AddressSpace::Uniform) => 3,
                        _ => panic!("unexpected PBR resource"),
                    };
                    counts[kind] += 1;
                    if binding.group == 1 {
                        lighting[kind] += 1;
                        if kind == 0 {
                            lighting_images_used.push(binding.binding);
                        }
                    }
                }
                assert!(
                    counts[2] <= 4,
                    "PBR storage exceeds the supported four-slot budget: {counts:?}"
                );
                assert!(counts[3] <= 12, "PBR uniforms exceed the portable budget: {counts:?}");
                assert_eq!(
                    lighting[2], 3,
                    "one canonical atlas joins lights and the packed cluster buffer"
                );
                let params = module
                    .global_variables
                    .iter()
                    .find(|(_, global)| {
                        global
                            .binding
                            .as_ref()
                            .is_some_and(|binding| binding.group == 1 && binding.binding == 1)
                    })
                    .unwrap()
                    .1;
                assert_eq!(params.space, naga::AddressSpace::Uniform);
                let shadowed = variant.defines.contains("HAS_SHADOWS");
                let cookies = variant.defines.contains("HAS_COOKIES");
                let lighting_images = (if shadowed { 9 } else { 5 }) + u32::from(cookies) + u32::from(reflections);
                let other_images = if set.name == PBR_GBUFFER.name {
                    10 + u32::from(*name == "fs_transmissive")
                } else {
                    6
                };
                let layout_budget = lighting_images + other_images;
                assert!(
                    counts[0] <= layout_budget,
                    "{} {:?} {name}: used {counts:?}, declared image budget {layout_budget}",
                    set.name,
                    variant.defines
                );
                assert!(
                    lighting[0] <= lighting_images,
                    "reached lighting images exceed their actual layout"
                );
                if !cookies {
                    if !shadowed {
                        assert!(layout_budget <= 16);
                    }
                } else {
                    let key = (set.name, *name, shadowed, true, reflections);
                    if selectable_16.contains(&key) {
                        assert!(
                            layout_budget <= 16,
                            "{} {:?} {name}: selectable at 16 with layout_budget={layout_budget}",
                            set.name,
                            variant.defines
                        );
                    } else {
                        assert!(
                            selectable_32.contains(&key),
                            "{} {:?} {name}: cookie entry unreachable at both 16 and 32",
                            set.name,
                            variant.defines
                        );
                    }
                }
                println!(
                    "LI28 budget {} {:?} {name}: selected [images,samplers,storage,uniform]={counts:?}, group1={lighting:?}, reached lighting images={lighting_images_used:?}, layout image budget={layout_budget}",
                    set.name, variant.defines
                );
                entries += 1;
            }
        }
    }
    let expected = PBR_GBUFFER.define_sets.len()
        + PBR_GBUFFER
            .define_sets
            .iter()
            .filter(|defines| !defines.contains(&"HAS_SSR"))
            .count()
        + PBR_DEFERRED_LIGHTING.define_sets.len();
    assert_eq!(
        entries, expected,
        "expected every active forward/transmissive/deferred pipeline variant"
    );
}

#[test]
fn canonical_lookup_preserves_portable_pbr_binding_budget() {
    let selectable_16 = selectable_pbr_entries(16);
    let selectable_32 = selectable_pbr_entries(32);
    assert_cookie_high_limit_entries_unreachable_at_16(&selectable_16, &selectable_32);
    for set in [&PBR_GBUFFER, &PBR_DEFERRED_LIGHTING] {
        for variant in validate_variant_set(set).unwrap_or_else(|error| panic!("{error}")) {
            let module = naga::front::wgsl::parse_str(&variant.wgsl).unwrap();
            let info =
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                    .validate(&module)
                    .unwrap();
            let shadowed = variant.defines.contains("HAS_SHADOWS");
            let mut declared = (0, 0);
            for (_, global) in module.global_variables.iter() {
                let Some(binding) = &global.binding else {
                    continue;
                };
                if binding.group != 1 {
                    continue;
                }
                match module.types[global.ty].inner {
                    naga::TypeInner::Image {
                        class: naga::ImageClass::Sampled { .. } | naga::ImageClass::Depth { .. },
                        ..
                    } => declared.0 += 1,
                    naga::TypeInner::Sampler { .. } => declared.1 += 1,
                    _ => {}
                }
            }
            let cookies = u32::from(variant.defines.contains("HAS_COOKIES"));
            let reflections = u32::from(variant.defines.contains("HAS_SSR"));
            assert_eq!(
                declared,
                if shadowed {
                    (9 + cookies + reflections, 4)
                } else {
                    (5 + cookies + reflections, 2)
                }
            );
            for (index, entry) in module.entry_points.iter().enumerate() {
                if entry.stage != naga::ShaderStage::Fragment {
                    continue;
                }
                // The actual transmissive pipeline never selects an SSR module.
                if entry.name == "fs_transmissive" && variant.defines.contains("HAS_SSR") {
                    continue;
                }
                let usage = info.get_entry_point(index);
                let mut sampled = 0;
                let mut samplers = 0;
                for (handle, global) in module.global_variables.iter() {
                    if usage[handle].is_empty() {
                        continue;
                    }
                    match module.types[global.ty].inner {
                        naga::TypeInner::Image {
                            class: naga::ImageClass::Sampled { .. } | naga::ImageClass::Depth { .. },
                            ..
                        } => sampled += 1,
                        naga::TypeInner::Sampler { .. } => samplers += 1,
                        _ => {}
                    }
                }
                if cookies == 0 {
                    if !shadowed {
                        assert!(
                            sampled <= 16 && samplers <= 16,
                            "{} {:?} {}: {sampled} images/{samplers} samplers",
                            set.name,
                            variant.defines,
                            entry.name
                        );
                    }
                } else {
                    let key = (set.name, entry.name.as_str(), shadowed, true, reflections > 0);
                    let gbuffer_non_lit =
                        set.name == PBR_GBUFFER.name && matches!(entry.name.as_str(), "fs_main" | "fs_depth_normal");
                    if gbuffer_non_lit || selectable_16.contains(&key) {
                        assert!(
                            sampled <= 16 && samplers <= 16,
                            "{} {:?} {}: {sampled} images/{samplers} samplers",
                            set.name,
                            variant.defines,
                            entry.name
                        );
                    } else {
                        assert!(
                            selectable_32.contains(&key) && sampled <= 32 && samplers <= 16,
                            "{} {:?} {}: {sampled} images/{samplers} samplers",
                            set.name,
                            variant.defines,
                            entry.name
                        );
                    }
                }
                println!(
                    "lookup-budget {} {:?} {}: {sampled} images/{samplers} samplers; lighting declarations {declared:?}",
                    set.name, variant.defines, entry.name
                );
            }
        }
    }
}
