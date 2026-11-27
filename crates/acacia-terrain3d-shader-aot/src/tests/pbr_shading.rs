//! The terrain forward entry uses the shared PBR call graph and binding ABI.
use std::collections::BTreeSet;

use acacia_shader::{ShaderVariantSet, validate_variant_set};
use acacia_shader_test_support::reachability::{SHADING_FUNCTIONS, reached_functions};

fn terrain_forward() -> &'static ShaderVariantSet {
    acacia_terrain::TERRAIN_SHADER_VARIANTS
        .iter()
        .find(|set| set.name == "terrain_forward")
        .expect("the terrain registers its actual forward shader")
}

#[test]
fn terrain_forward_uses_the_shared_direct_and_indirect_call_graph() {
    for variant in validate_variant_set(terrain_forward()).unwrap() {
        let reached = reached_functions(&variant.wgsl, "fs_forward_main");
        for name in SHADING_FUNCTIONS {
            assert!(
                reached.contains(name),
                "terrain {:?} forward entry does not reach {name}: {reached:?}",
                variant.defines
            );
        }
    }
}

#[test]
fn terrain_forward_selected_entries_match_shared_bindings_and_portable_limits() {
    let mut covered = BTreeSet::new();
    for variant in validate_variant_set(terrain_forward()).unwrap() {
        let module = naga::front::wgsl::parse_str(&variant.wgsl).unwrap();
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
        let used = |name: &str| {
            let index = module
                .entry_points
                .iter()
                .position(|entry| entry.name == name)
                .unwrap();
            let entry = info.get_entry_point(index);
            module
                .global_variables
                .iter()
                .filter_map(|(handle, variable)| {
                    variable
                        .binding
                        .filter(|_| !entry[handle].is_empty())
                        .map(|binding| ((binding.group, binding.binding), handle))
                })
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let vertex = used("vs_main");
        let fragment = used("fs_forward_main");
        let camera = &module.global_variables[*vertex.get(&(0, 0)).expect("vertex camera")];
        assert_eq!(
            module.types[camera.ty].inner.size(module.to_ctx()) as usize,
            std::mem::size_of::<acacia_material::CameraUniforms>(),
            "terrain must use the same actual current-output camera ABI as mesh lighting"
        );
        for binding in [(0, 0), (2, 0), (2, 1), (3, 0), (3, 1), (3, 7), (3, 9)] {
            assert!(
                vertex.contains_key(&binding),
                "vertex misses {binding:?}: {vertex:?}"
            );
        }
        for binding in [0, 1, 2, 3, 10, 11, 12, 13, 14, 15, 16, 18, 19, 20, 22] {
            assert!(
                fragment.contains_key(&(1, binding)),
                "terrain lighting misses group1/{binding}: {fragment:?}"
            );
        }
        for binding in [
            (0, 0),
            (2, 0),
            (2, 2),
            (3, 0),
            (3, 2),
            (3, 3),
            (3, 4),
            (3, 6),
            (3, 7),
            (3, 8),
        ] {
            assert!(
                fragment.contains_key(&binding),
                "fragment misses {binding:?}: {fragment:?}"
            );
        }
        assert!(
            !fragment.contains_key(&(3, 9)),
            "precomputed terrain normals are vertex-only"
        );
        let shadowed = variant.defines.contains("HAS_SHADOWS");
        covered.insert(shadowed);
        for binding in [4, 5, 6, 7, 8, 9, 21] {
            assert_eq!(
                fragment.contains_key(&(1, binding)),
                shadowed,
                "shadow binding {binding}"
            );
        }
        // Actual selected entry-point reachability counts, including resources
        // reachable through all shared includes and runtime-controlled branches.
        for (entry, bindings) in [("vs_main", &vertex), ("fs_forward_main", &fragment)] {
            let textures = bindings
                .values()
                .filter(|handle| {
                    matches!(
                        module.types[module.global_variables[**handle].ty].inner,
                        naga::TypeInner::Image {
                            class: naga::ImageClass::Sampled { .. }
                                | naga::ImageClass::Depth { .. },
                            ..
                        }
                    )
                })
                .count();
            let samplers = bindings
                .values()
                .filter(|handle| {
                    matches!(
                        module.types[module.global_variables[**handle].ty].inner,
                        naga::TypeInner::Sampler { .. }
                    )
                })
                .count();
            assert!(
                textures <= 16 && samplers <= 16,
                "{entry} {:?}: textures={textures}, samplers={samplers}",
                variant.defines
            );
        }
    }
    assert_eq!(covered, BTreeSet::from([false, true]));
}
