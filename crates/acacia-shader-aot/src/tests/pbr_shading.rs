//! The deferred lighting pass and forward PBR shade through the one
//! `shaders/pbr/shading` include.

use acacia_material::shader_registry::{PBR_DEFERRED_LIGHTING, PBR_GBUFFER};

use super::*;

mod terrain;

const SHADING_DIR: &str = "shaders/pbr/shading/";

/// The functions both paths light their surfaces with, a Hair surface's
/// strands and an Eye's iris normal among them.
const SHADING_FUNCTIONS: [&str; 6] = [
    "shade_indirect",
    "shade_direct",
    "shade_light",
    "shadow_visibility",
    "hair_bsdf",
    "surface_diffuse_normal",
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
