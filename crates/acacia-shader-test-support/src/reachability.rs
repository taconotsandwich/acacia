use std::collections::BTreeSet;

/// The functions both paths light their surfaces with, a Hair surface's
/// strands and an Eye's iris normal among them.
pub const SHADING_FUNCTIONS: [&str; 8] = [
    "shade_indirect",
    "baked_diffuse_irradiance",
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
pub fn reached_functions(wgsl: &str, entry: &str) -> BTreeSet<String> {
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
