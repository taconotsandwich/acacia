use std::collections::BTreeSet;

mod structure;

use self::structure::function_exports;

pub(super) const WEB_ENTRY_EXPORT: &str = "acacia_runtime_run_web";

pub(super) fn require_function_export(
    bytes: &[u8],
    expected: &str,
) -> Result<BTreeSet<String>, String> {
    let exports = function_exports(bytes)?;
    if !exports.contains(expected) {
        return Err(format!(
            "WebAssembly artifact does not export function `{expected}`"
        ));
    }
    Ok(exports)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module_with_exports(exports: &[(&str, u8)]) -> Vec<u8> {
        module_with_body_and_exports(&[0, 0x0b], exports)
    }

    fn module_with_body(body: &[u8]) -> Vec<u8> {
        module_with_body_and_exports(body, &[(WEB_ENTRY_EXPORT, 0)])
    }

    fn module_with_body_and_exports(body: &[u8], exports: &[(&str, u8)]) -> Vec<u8> {
        let mut module = header();
        module.extend(type_section(1));
        module.extend(function_section_with_types(&[0]));
        module.extend(memory_section());
        module.extend(export_section(exports));
        module.extend(code_section(&[body]));
        module
    }

    fn header() -> Vec<u8> {
        b"\0asm\x01\0\0\0".to_vec()
    }

    fn type_section(count: u32) -> Vec<u8> {
        let mut payload = Vec::new();
        push_var_u32(&mut payload, count);
        for _ in 0..count {
            payload.extend_from_slice(&[0x60, 0, 0]);
        }
        standard_section(1, payload)
    }

    fn function_section_with_types(type_indices: &[u32]) -> Vec<u8> {
        let mut payload = Vec::new();
        push_var_u32(&mut payload, type_indices.len() as u32);
        for type_index in type_indices {
            push_var_u32(&mut payload, *type_index);
        }
        standard_section(3, payload)
    }

    fn memory_section() -> Vec<u8> {
        standard_section(5, vec![1, 0, 1])
    }

    fn export_section(exports: &[(&str, u8)]) -> Vec<u8> {
        let indexed = exports
            .iter()
            .map(|(name, kind)| (*name, *kind, 0))
            .collect::<Vec<_>>();
        indexed_export_section(&indexed)
    }

    fn indexed_export_section(exports: &[(&str, u8, u32)]) -> Vec<u8> {
        let mut payload = Vec::new();
        push_var_u32(&mut payload, exports.len() as u32);
        for (name, kind, index) in exports {
            push_var_u32(&mut payload, name.len() as u32);
            payload.extend_from_slice(name.as_bytes());
            payload.push(*kind);
            push_var_u32(&mut payload, *index);
        }
        standard_section(7, payload)
    }

    fn code_section(bodies: &[&[u8]]) -> Vec<u8> {
        let mut payload = Vec::new();
        push_var_u32(&mut payload, bodies.len() as u32);
        for body in bodies {
            push_var_u32(&mut payload, body.len() as u32);
            payload.extend_from_slice(body);
        }
        standard_section(10, payload)
    }

    fn standard_section(id: u8, payload: Vec<u8>) -> Vec<u8> {
        let mut section = vec![id];
        push_var_u32(&mut section, payload.len() as u32);
        section.extend(payload);
        section
    }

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

    fn assert_invalid(module: &[u8]) {
        let error = function_exports(module).unwrap_err();
        assert!(
            error.starts_with("invalid WebAssembly module:"),
            "unexpected validation error: {error}"
        );
    }

    #[test]
    fn independent_validator_requires_the_exact_function_export() {
        let module = module_with_exports(&[
            ("memory", 2),
            (WEB_ENTRY_EXPORT, 0),
            ("acacia_web_bridge_alloc", 0),
        ]);

        assert_eq!(
            require_function_export(&module, WEB_ENTRY_EXPORT).unwrap(),
            BTreeSet::from([
                WEB_ENTRY_EXPORT.to_owned(),
                "acacia_web_bridge_alloc".to_owned(),
            ])
        );
    }

    #[test]
    fn similar_name_non_function_and_custom_section_are_negative_controls() {
        let similar = module_with_exports(&[("acacia_runtime_run_web_extra", 0)]);
        let non_function = module_with_exports(&[(WEB_ENTRY_EXPORT, 2)]);
        let mut custom = header();
        let mut custom_payload = Vec::new();
        push_var_u32(&mut custom_payload, WEB_ENTRY_EXPORT.len() as u32);
        custom_payload.extend_from_slice(WEB_ENTRY_EXPORT.as_bytes());
        custom.extend(standard_section(0, custom_payload));

        for module in [&similar, &non_function, &custom] {
            assert_eq!(
                require_function_export(module, WEB_ENTRY_EXPORT).unwrap_err(),
                "WebAssembly artifact does not export function `acacia_runtime_run_web`"
            );
        }
    }

    #[test]
    fn malformed_binary_and_duplicate_exports_are_rejected() {
        let mut truncated = module_with_exports(&[(WEB_ENTRY_EXPORT, 0)]);
        truncated.pop();
        assert_invalid(&truncated);

        assert_invalid(b"\0asm\x01\0\0\0\x07\x80\x80\x80\x80\x10");

        let mut duplicate_section = header();
        duplicate_section.extend(type_section(1));
        duplicate_section.extend(function_section_with_types(&[0]));
        duplicate_section.extend(export_section(&[(WEB_ENTRY_EXPORT, 0)]));
        duplicate_section.extend(export_section(&[(WEB_ENTRY_EXPORT, 0)]));
        assert_invalid(&duplicate_section);

        let duplicate_name = module_with_exports(&[(WEB_ENTRY_EXPORT, 0), (WEB_ENTRY_EXPORT, 2)]);
        assert_invalid(&duplicate_name);
    }

    #[test]
    fn missing_indices_and_malformed_imports_are_rejected() {
        let mut missing = header();
        missing.extend(type_section(1));
        missing.extend(function_section_with_types(&[0]));
        missing.extend(indexed_export_section(&[(WEB_ENTRY_EXPORT, 0, 1)]));
        missing.extend(code_section(&[&[0, 0x0b]]));
        assert_invalid(&missing);

        assert_invalid(b"\0asm\x01\0\0\0\x02\x06\x01\x01m\x01f\x05");

        let mut imported = header();
        imported.extend(type_section(1));
        imported.extend_from_slice(b"\x02\x07\x01\x01m\x01f\x00\x00");
        imported.extend(export_section(&[(WEB_ENTRY_EXPORT, 0)]));
        assert_eq!(
            require_function_export(&imported, WEB_ENTRY_EXPORT).unwrap(),
            BTreeSet::from([WEB_ENTRY_EXPORT.to_owned()])
        );
    }

    #[test]
    fn defined_functions_require_types_code_and_ordered_sections() {
        let mut missing_type = header();
        missing_type.extend(function_section_with_types(&[0]));
        missing_type.extend(export_section(&[(WEB_ENTRY_EXPORT, 0)]));
        missing_type.extend(code_section(&[&[0, 0x0b]]));
        assert_invalid(&missing_type);

        let mut missing_code = header();
        missing_code.extend(type_section(1));
        missing_code.extend(function_section_with_types(&[0]));
        missing_code.extend(export_section(&[(WEB_ENTRY_EXPORT, 0)]));
        assert_invalid(&missing_code);

        let mut out_of_order = header();
        out_of_order.extend(function_section_with_types(&[]));
        out_of_order.extend(type_section(1));
        assert_invalid(&out_of_order);
    }

    #[test]
    fn malformed_and_unloadable_instruction_streams_cannot_qualify() {
        for body in [
            &[0, 0xff, 0x0b][..],
            &[0, 0x05, 0x0b],
            &[0, 0x10, 0x01, 0x0b],
            &[0, 0x41, 0x01, 0x0b],
            &[0, 0x02, 0x40, 0x0b],
        ] {
            assert_invalid(&module_with_body(body));
        }
    }

    #[test]
    fn malformed_non_export_sections_cannot_hide_behind_a_valid_export() {
        let mut malformed_memory = header();
        malformed_memory.extend(type_section(1));
        malformed_memory.extend(function_section_with_types(&[0]));
        malformed_memory.extend(standard_section(5, vec![1, 0xff]));
        malformed_memory.extend(export_section(&[(WEB_ENTRY_EXPORT, 0)]));
        malformed_memory.extend(code_section(&[&[0, 0x0b]]));
        assert_invalid(&malformed_memory);

        let mut invalid_type = header();
        invalid_type.extend(type_section(1));
        invalid_type.extend(function_section_with_types(&[1]));
        invalid_type.extend(code_section(&[&[0, 0x0b]]));
        assert_invalid(&invalid_type);
    }
}
