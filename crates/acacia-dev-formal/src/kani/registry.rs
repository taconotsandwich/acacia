use serde::Serialize;

use acacia_dev_support::dev_tools::PINS;

#[derive(Serialize)]
pub(super) struct Proof {
    pub name: &'static str,
    pub scope: &'static str,
}

#[derive(Serialize)]
pub(super) struct Group {
    pub package: &'static str,
    pub no_default_features: bool,
    pub proofs: &'static [Proof],
}

pub(super) const GROUPS: &[Group] = &[
    Group {
        package: "acacia-ecs",
        no_default_features: true,
        proofs: &[
            Proof {
                name: "layers::proofs::contact_symmetry",
                scope: "all four u32 masks; mutual contact symmetry and query independence",
            },
            Proof {
                name: "layers::proofs::contact_requires_both_permissions",
                scope: "all four u32 masks; independent 32-bit scan specification",
            },
            Proof {
                name: "layers::proofs::query_and_render_membership",
                scope: "all u32 masks; independent 32-bit overlap specification",
            },
            Proof {
                name: "layers::proofs::render_edits_preserve_other_bits",
                scope: "all u32 masks and valid edit/observation bits; one edit and repeat",
            },
            Proof {
                name: "tags::gameplay::proofs::registry_id_capacity",
                scope: "all usize indices; u32 tag ID capacity rejects overflow without truncation",
            },
            Proof {
                name: "tags::gameplay::proofs::membership_edits",
                scope: "all u32 IDs; sorted two-member initial state; insert/remove and repeat",
            },
            Proof {
                name: "tags::gameplay::proofs::name_grammar",
                scope: "all byte strings of length 0 through 5; independent ASCII grammar",
            },
            Proof {
                name: "tags::gameplay::proofs::matching_modes",
                scope: "A, A.B, AB entries; every membership/request subset, matching mode and descendant flag",
            },
            Proof {
                name: "tags::gameplay::proofs::registry_entry_allocation",
                scope: "two entry slots with optional retained A and a tombstone; append B preserves retained IDs and never reuses retired slots",
            },
            Proof {
                name: "tags::gameplay::proofs::registry_ancestry",
                scope: "five ASCII uppercase/dot bytes; every dot-boundary ancestor prefix and no other prefix",
            },
            Proof {
                name: "archetype::activity::proofs::bit_edits_and_chunk_masks",
                scope: "all u64 row masks and valid row positions; one edit; full and empty chunk predicates",
            },
            Proof {
                name: "archetype::activity::proofs::move_across_word_boundary",
                scope: "64 rows plus one symbolic tail; arbitrary removal/observation row and tail activation stamps",
            },
            Proof {
                name: "archetype::activity::proofs::component_enable_transition",
                scope: "one component row; enableable or ordinary type; arbitrary initial bit, either enable direction, hierarchy activity and all monotonic u64 stamps; rejection and repeated edit",
            },
            Proof {
                name: "archetype::activity::proofs::activation_stamps",
                scope: "one row; all monotonic u64 stamps; either activation direction and arbitrary reader cursor",
            },
            Proof {
                name: "query::policy::proofs::required_component_visibility",
                scope: "all u64 masks; 64 rows; zero through two required component tracks; both policies",
            },
        ],
    },
    Group {
        package: "acacia-physics2d-rapier",
        no_default_features: false,
        proofs: &[
            Proof {
                name: "backend::group_proofs::contact_group_mapping",
                scope: "all four u32 masks; actual Rapier interaction groups and defaults",
            },
            Proof {
                name: "backend::proofs::query_membership_predicate",
                scope: "all u32 masks; actual ball collider; explicit or default query mask",
            },
        ],
    },
    Group {
        package: "acacia-physics3d-rapier",
        no_default_features: false,
        proofs: &[
            Proof {
                name: "backend::builders::group_proofs::contact_group_mapping",
                scope: "all four u32 masks; actual Rapier interaction groups and defaults",
            },
            Proof {
                name: "backend::query::proofs::query_membership_predicate",
                scope: "all u32 masks; actual ball collider and query predicate",
            },
        ],
    },
    Group {
        package: "acacia-project",
        no_default_features: false,
        proofs: &[
            Proof {
                name: "classification::proofs::exact_membership_rename_and_reverse",
                scope: "names A and AB; forward and inverse membership edits; unrelated AB preserved",
            },
            Proof {
                name: "classification::proofs::descendant_membership_rename_and_reverse",
                scope: "names A.B and AB; forward and inverse descendant membership edits; unrelated AB preserved",
            },
            Proof {
                name: "classification::proofs::non_string_membership_rejected",
                scope: "missing string membership; rejection preserves the existing membership accumulator",
            },
            Proof {
                name: "classification::proofs::rejected_tag_edits",
                scope: "one used tag deletion or two-member duplicate rename; production edit rejection",
            },
        ],
    },
];

pub(crate) fn contract() -> serde_json::Value {
    serde_json::json!({
        "kani": PINS.kani_verifier,
        "cbmc": acacia_dev_support::kani_setup::CBMC_VERSION,
        "rustc": super::RUSTC_VERSION,
        "solver": "cadical",
        "default_unwind": 1,
        "harness_timeout_seconds": super::HARNESS_TIMEOUT_SECONDS,
        "checks": "all Kani defaults, including unwinding assertions and assertion reachability",
        "assumptions": "Sequential execution. Harness scopes are finite. Allocator, Rust/Kani/CBMC semantics and toolchain correctness are trusted. Native integration tests cover map-backed registry reconfiguration, World routing, recursive editor tables, full editor undo/cache/filesystem workflows, rendering and physics pipelines; these proofs do not establish concurrency or whole-engine correctness.",
        "groups": GROUPS,
    })
}
