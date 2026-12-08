use super::{
    preflight::{CoreWasmLimits, REVIEWED_CORE_WASM_LIMITS, preflight_core_module},
    validate_bounded_core_wasm, validate_bounded_core_wasm_with_limits,
};

fn push_var_u32(output: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        output.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn core_module(sections: impl IntoIterator<Item = (u8, Vec<u8>)>) -> Vec<u8> {
    let mut module = b"\0asm\x01\0\0\0".to_vec();
    for (id, payload) in sections {
        module.push(id);
        push_var_u32(&mut module, payload.len() as u32);
        module.extend(payload);
    }
    module
}

fn function_types(signatures: &[(usize, usize)]) -> Vec<u8> {
    let mut payload = Vec::new();
    push_var_u32(&mut payload, signatures.len() as u32);
    for (params, results) in signatures {
        payload.push(0x60);
        push_var_u32(&mut payload, *params as u32);
        payload.extend(std::iter::repeat_n(0x7f, *params));
        push_var_u32(&mut payload, *results as u32);
        payload.extend(std::iter::repeat_n(0x7f, *results));
    }
    payload
}

fn function_section(type_indices: &[u32]) -> Vec<u8> {
    let mut payload = Vec::new();
    push_var_u32(&mut payload, type_indices.len() as u32);
    for index in type_indices {
        push_var_u32(&mut payload, *index);
    }
    payload
}

fn export_section(name: &str) -> Vec<u8> {
    let mut payload = vec![1];
    push_var_u32(&mut payload, name.len() as u32);
    payload.extend(name.as_bytes());
    payload.extend_from_slice(&[0, 0]);
    payload
}

fn code_section(bodies: &[Vec<u8>]) -> Vec<u8> {
    let mut payload = Vec::new();
    push_var_u32(&mut payload, bodies.len() as u32);
    for body in bodies {
        push_var_u32(&mut payload, body.len() as u32);
        payload.extend(body);
    }
    payload
}

fn local_body(groups: &[(u32, u8)], instructions: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    push_var_u32(&mut body, groups.len() as u32);
    for (count, value_type) in groups {
        push_var_u32(&mut body, *count);
        body.push(*value_type);
    }
    body.extend(instructions);
    body
}

fn function_module(body: Vec<u8>, export: Option<&str>) -> Vec<u8> {
    let mut sections = vec![(1, function_types(&[(0, 0)])), (3, function_section(&[0]))];
    if let Some(name) = export {
        sections.push((7, export_section(name)));
    }
    sections.push((10, code_section(&[body])));
    core_module(sections)
}

fn function_elements(item_counts: &[usize]) -> Vec<u8> {
    let mut payload = Vec::new();
    push_var_u32(&mut payload, item_counts.len() as u32);
    for item_count in item_counts {
        payload.extend_from_slice(&[1, 0]);
        push_var_u32(&mut payload, *item_count as u32);
        payload.extend(std::iter::repeat_n(0, *item_count));
    }
    payload
}

fn limits() -> CoreWasmLimits {
    REVIEWED_CORE_WASM_LIMITS
}

#[test]
fn shared_validator_returns_exact_exports_and_code_count() {
    let name = "acacia_runtime_run_web";
    let module = function_module(local_body(&[], &[0x0b]), Some(name));
    let validated = validate_bounded_core_wasm(&module).unwrap();
    assert_eq!(validated.code_body_count(), 1);
    assert_eq!(
        validated.into_function_exports(),
        [name.to_owned()].into_iter().collect()
    );
}

#[test]
fn non_core_and_post_wasm2_features_are_rejected() {
    let component = b"\0asm\x0d\0\x01\0";
    assert!(
        validate_bounded_core_wasm(component)
            .unwrap_err()
            .contains("not an executable core version-1 module")
    );

    let tail_call = function_module(local_body(&[], &[0x12, 0, 0x0b]), None);
    assert!(validate_bounded_core_wasm(&tail_call).is_err());
}

#[test]
fn injected_file_section_byte_and_section_count_limits_are_exact() {
    let empty = core_module([]);
    let mut exact = limits();
    exact.max_file_bytes = empty.len();
    validate_bounded_core_wasm_with_limits(&empty, exact).unwrap();
    exact.max_file_bytes -= 1;
    assert!(
        validate_bounded_core_wasm_with_limits(&empty, exact)
            .unwrap_err()
            .contains("module bytes")
    );

    let two_custom = core_module([(0, vec![0]), (0, vec![0])]);
    let mut exact = limits();
    exact.max_sections = 2;
    exact.max_section_bytes = 1;
    preflight_core_module(&two_custom, exact).unwrap();
    exact.max_sections = 1;
    assert!(
        preflight_core_module(&two_custom, exact)
            .unwrap_err()
            .contains("section count 2")
    );
    exact.max_sections = 2;
    exact.max_section_bytes = 0;
    assert!(
        preflight_core_module(&two_custom, exact)
            .unwrap_err()
            .contains("section byte length 1")
    );
}

#[test]
fn every_simple_top_level_vector_is_bounded_before_wasmparser() {
    for (section_id, label) in [
        (2, "imports"),
        (3, "functions"),
        (4, "tables"),
        (5, "memories"),
        (6, "globals"),
        (7, "exports"),
        (11, "data segments"),
    ] {
        let mut exact_payload = Vec::new();
        push_var_u32(&mut exact_payload, 2);
        let exact_module = core_module([(section_id, exact_payload)]);
        let mut exact = limits();
        exact.max_imports = 2;
        exact.max_functions = 2;
        exact.max_tables = 2;
        exact.max_memories = 2;
        exact.max_globals = 2;
        exact.max_exports = 2;
        exact.max_data_segments = 2;
        preflight_core_module(&exact_module, exact).unwrap();

        let mut over_payload = Vec::new();
        push_var_u32(&mut over_payload, 3);
        let over_module = core_module([(section_id, over_payload)]);
        assert!(
            preflight_core_module(&over_module, exact)
                .unwrap_err()
                .contains(&format!("{label} 3")),
            "{label}"
        );
    }
}

#[test]
fn signature_per_type_and_aggregate_limits_are_exact() {
    let exact_module = core_module([(1, function_types(&[(2, 2)]))]);
    let mut exact = limits();
    exact.max_types = 1;
    exact.max_signature_params = 2;
    exact.max_signature_results = 2;
    exact.max_aggregate_params = 2;
    exact.max_aggregate_results = 2;
    preflight_core_module(&exact_module, exact).unwrap();

    let too_many_params = core_module([(1, function_types(&[(3, 2)]))]);
    assert!(
        preflight_core_module(&too_many_params, exact)
            .unwrap_err()
            .contains("function parameter count 3")
    );
    let too_many_results = core_module([(1, function_types(&[(2, 3)]))]);
    assert!(
        preflight_core_module(&too_many_results, exact)
            .unwrap_err()
            .contains("function result count 3")
    );

    let aggregate_module = core_module([(1, function_types(&[(2, 2), (2, 2)]))]);
    exact.max_types = 2;
    exact.max_aggregate_params = 4;
    exact.max_aggregate_results = 4;
    preflight_core_module(&aggregate_module, exact).unwrap();
    exact.max_aggregate_params = 3;
    assert!(
        preflight_core_module(&aggregate_module, exact)
            .unwrap_err()
            .contains("aggregate parameters 4")
    );
    exact.max_aggregate_params = 4;
    exact.max_aggregate_results = 3;
    assert!(
        preflight_core_module(&aggregate_module, exact)
            .unwrap_err()
            .contains("aggregate results 4")
    );
}

#[test]
fn explicit_rec_groups_gc_types_and_huge_nested_counts_are_compact_rejections() {
    let mut recursive = vec![1, 0x4e];
    push_var_u32(&mut recursive, u32::MAX);
    assert!(
        preflight_core_module(&core_module([(1, recursive)]), limits())
            .unwrap_err()
            .contains("explicit recursive groups")
    );

    for form in [0x4f_u8, 0x50] {
        let mut subtyping = vec![1, form];
        push_var_u32(&mut subtyping, u32::MAX);
        assert!(
            preflight_core_module(&core_module([(1, subtyping)]), limits())
                .unwrap_err()
                .contains("subtyping")
        );
    }

    let mut structure = vec![1, 0x5f];
    push_var_u32(&mut structure, u32::MAX);
    assert!(
        preflight_core_module(&core_module([(1, structure)]), limits())
            .unwrap_err()
            .contains("GC struct types")
    );

    let mut huge_params = vec![1, 0x60];
    push_var_u32(&mut huge_params, u32::MAX);
    assert!(
        preflight_core_module(&core_module([(1, huge_params)]), limits())
            .unwrap_err()
            .contains("function parameter count 4294967295")
    );
}

#[test]
fn element_item_per_segment_and_aggregate_limits_are_exact() {
    let exact_module = core_module([(9, function_elements(&[2]))]);
    let mut exact = limits();
    exact.max_element_segments = 2;
    exact.max_element_items = 2;
    exact.max_aggregate_element_items = 2;
    preflight_core_module(&exact_module, exact).unwrap();
    let over_module = core_module([(9, function_elements(&[3]))]);
    assert!(
        preflight_core_module(&over_module, exact)
            .unwrap_err()
            .contains("element item count 3")
    );

    let aggregate_module = core_module([(9, function_elements(&[2, 2]))]);
    exact.max_aggregate_element_items = 4;
    preflight_core_module(&aggregate_module, exact).unwrap();
    exact.max_aggregate_element_items = 3;
    assert!(
        preflight_core_module(&aggregate_module, exact)
            .unwrap_err()
            .contains("aggregate element items 4")
    );

    let mut malicious = vec![1, 1, 0];
    push_var_u32(&mut malicious, u32::MAX);
    assert!(
        preflight_core_module(&core_module([(9, malicious)]), limits())
            .unwrap_err()
            .contains("element item count 4294967295")
    );
}

#[test]
fn code_body_byte_and_aggregate_limits_are_exact() {
    let body = local_body(&[], &[0x0b]);
    let module = core_module([(10, code_section(std::slice::from_ref(&body)))]);
    let mut exact = limits();
    exact.max_code_bodies = 2;
    exact.max_code_body_bytes = body.len();
    exact.max_aggregate_code_bytes = body.len();
    preflight_core_module(&module, exact).unwrap();
    exact.max_code_body_bytes -= 1;
    assert!(
        preflight_core_module(&module, exact)
            .unwrap_err()
            .contains("function body byte length 2")
    );

    let aggregate_module = core_module([(10, code_section(&[body.clone(), body]))]);
    exact.max_code_body_bytes = 2;
    exact.max_aggregate_code_bytes = 4;
    preflight_core_module(&aggregate_module, exact).unwrap();
    exact.max_aggregate_code_bytes = 3;
    assert!(
        preflight_core_module(&aggregate_module, exact)
            .unwrap_err()
            .contains("aggregate function body bytes 4")
    );
}

#[test]
fn local_group_per_body_local_and_aggregate_limits_are_exact() {
    let grouped = local_body(&[(0, 0x7f), (0, 0x7f)], &[0x0b]);
    let grouped_module = core_module([(10, code_section(std::slice::from_ref(&grouped)))]);
    let mut exact = limits();
    exact.max_code_bodies = 2;
    exact.max_local_groups = 2;
    exact.max_aggregate_local_groups = 2;
    preflight_core_module(&grouped_module, exact).unwrap();

    let mut malicious_body = Vec::new();
    push_var_u32(&mut malicious_body, u32::MAX);
    malicious_body.push(0x0b);
    let malicious = core_module([(10, code_section(&[malicious_body]))]);
    assert!(
        preflight_core_module(&malicious, exact)
            .unwrap_err()
            .contains("local declaration groups 4294967295")
    );

    let locals = local_body(&[(2, 0x7f)], &[0x0b]);
    let locals_module = core_module([(10, code_section(std::slice::from_ref(&locals)))]);
    exact.max_locals_per_body = 2;
    exact.max_aggregate_locals = 2;
    preflight_core_module(&locals_module, exact).unwrap();
    let too_many_locals = local_body(&[(3, 0x7f)], &[0x0b]);
    assert!(
        preflight_core_module(&core_module([(10, code_section(&[too_many_locals]))]), exact,)
            .unwrap_err()
            .contains("function locals 3")
    );

    let aggregate = core_module([(10, code_section(&[locals.clone(), locals]))]);
    exact.max_aggregate_local_groups = 2;
    exact.max_aggregate_locals = 4;
    preflight_core_module(&aggregate, exact).unwrap();
    exact.max_aggregate_locals = 3;
    assert!(
        preflight_core_module(&aggregate, exact)
            .unwrap_err()
            .contains("aggregate locals 4")
    );
}
