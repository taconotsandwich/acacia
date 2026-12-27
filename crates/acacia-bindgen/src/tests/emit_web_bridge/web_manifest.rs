    use crate::checkout::workspace_root;

    #[test]
    fn every_browser_descriptor_has_one_exact_rust_and_javascript_bridge() {
        let model = ApiModel::load_workspace(&workspace_root()).unwrap();
        let bridge = emit_web_bridge_rust(&model);
        let javascript = emit_web_bridge_js(&model);

        let errors = validate_web_model(&model, &bridge.rust_source, &bridge.js_library, &javascript);

        assert!(errors.is_empty(), "web descriptor drift:\n{}", errors.join("\n"));
    }

    #[test]
    fn web_descriptor_validator_rejects_missing_bridge_outputs() {
        let model = ApiModel::load_workspace(&workspace_root()).unwrap();
        let function = model
            .functions
            .iter()
            .find(|function| is_generic_web_bridged_function(function))
            .expect("negative-control web function must exist");
        let signature = expected_rust_signature(function);
        let rust_marker = format!("#[unsafe(no_mangle)]\npub extern \"C\" fn {signature} {{");
        let js_lib_marker = format!("  __acacia_web_{}: function(", function.name);
        let js_marker = format!("  \"{}\": {{", function.name);
        let bridge = emit_web_bridge_rust(&model);
        let rust_source = bridge.rust_source.replacen(&rust_marker, "", 1);
        let js_library = bridge.js_library.replacen(&js_lib_marker, "", 1);
        let javascript = emit_web_bridge_js(&model).replacen(&js_marker, "", 1);

        let errors = validate_web_model(&model, &rust_source, &js_library, &javascript);

        assert_eq!(
            errors,
            [
                format!("{} Rust bridge count is 0, expected 1", function.name),
                format!("{} JS library count is 0, expected 1", function.name),
                format!("{} JavaScript bridge count is 0, expected 1", function.name),
            ]
        );
    }

    fn is_hand_bridged_web_function(function: &crate::schema::FunctionDesc) -> bool {
        matches!(
            function.name.as_str(),
            "acacia_ui_free_string" | "acacia_web_fixed_arena_read" | "acacia_web_fixed_arena_write"
        )
    }

    fn is_generic_web_bridged_function(function: &crate::schema::FunctionDesc) -> bool {
        function.targets.includes_browser()
            && function.entry_point.is_empty()
            && !is_hand_bridged_web_function(function)
    }

    fn validate_web_model(
        model: &ApiModel,
        rust_source: &str,
        js_library: &str,
        javascript: &str,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        for ty in &model.types {
            if ty.kind == crate::schema::TypeKind::Struct {
                validate_rust_struct(ty, rust_source, &mut errors);
            }
        }
        for function in &model.functions {
            if is_hand_bridged_web_function(function) {
                continue;
            }
            let rust_marker = format!(
                "#[unsafe(no_mangle)]\npub extern \"C\" fn {} {{",
                expected_rust_signature(function)
            );
            let rust_count = rust_source.matches(&rust_marker).count();
            let js_lib_marker = format!("  __acacia_web_{}: function(", function.name);
            let js_lib_count = js_library.matches(&js_lib_marker).count();
            let js_marker = format!("  \"{}\": {{", function.name);
            let js_count = javascript.matches(&js_marker).count();
            if is_generic_web_bridged_function(function) {
                if rust_count != 1 {
                    errors.push(format!(
                        "{} Rust bridge count is {rust_count}, expected 1",
                        function.name
                    ));
                }
                if js_lib_count != 1 {
                    errors.push(format!(
                        "{} JS library count is {js_lib_count}, expected 1",
                        function.name
                    ));
                }
                if js_count != 1 {
                    errors.push(format!(
                        "{} JavaScript bridge count is {js_count}, expected 1",
                        function.name
                    ));
                }
            } else {
                if rust_count != 0 {
                    errors.push(format!(
                        "{} non-browser/alias Rust bridge count is {rust_count}, expected 0",
                        function.name
                    ));
                }
                if js_lib_count != 0 {
                    errors.push(format!(
                        "{} non-browser/alias JS library count is {js_lib_count}, expected 0",
                        function.name
                    ));
                }
                if js_count != 0 {
                    errors.push(format!(
                        "{} non-browser/alias JavaScript bridge count is {js_count}, expected 0",
                        function.name
                    ));
                }
            }
        }
        errors
    }

    fn validate_rust_struct(ty: &crate::schema::TypeDef, rust_source: &str, errors: &mut Vec<String>) {
        let rust_name = expected_rust_named_type(&ty.name);
        let declaration = format!("#[repr(C)]\n#[derive(Copy, Clone)]\npub struct {rust_name} {{");
        let declarations = rust_source.match_indices(&declaration).collect::<Vec<_>>();
        if declarations.len() != 1 {
            errors.push(format!("{} Rust struct declaration is missing or duplicated", ty.name));
            return;
        }
        let body = &rust_source[declarations[0].0..];
        let Some(end) = body.find("\n}\n") else {
            errors.push(format!("{} Rust struct declaration is incomplete", ty.name));
            return;
        };
        let fields_body = &body[..end];
        let after_struct = &body[end + 3..];
        for field in &ty.fields {
            let field_name = super::types::rust_ident(&field.name);
            let declaration = format!("    pub {field_name}: {},", expected_rust_type(&field.ty));
            if fields_body.matches(&declaration).count() != 1 {
                errors.push(format!(
                    "{}.{} Rust field declaration is missing or duplicated",
                    ty.name, field.name
                ));
            }
        }
        let size_assert = format!("assert!(core::mem::size_of::<{rust_name}>() ==");
        if !after_struct.starts_with("const _: () = {\n") || !after_struct.contains(&size_assert) {
            errors.push(format!("{} Rust struct layout assertion is missing", ty.name));
        }
    }

    fn expected_rust_signature(function: &crate::schema::FunctionDesc) -> String {
        let params = function
            .params
            .iter()
            .map(|param| {
                format!(
                    "{}: {}",
                    super::types::rust_ident(&param.name),
                    expected_rust_type(&param.ty)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let ret = expected_rust_type(&function.returns);
        if ret == "()" {
            format!("{}({params})", function.name)
        } else {
            format!("{}({params}) -> {ret}", function.name)
        }
    }

    fn expected_rust_type(ty: &str) -> String {
        if crate::schema::parse_asset_ref(ty).is_some() {
            return "AcaciaAssetRef".to_owned();
        }
        if let Some(callback) = crate::schema::parse_fn_pointer(ty) {
            let params = callback
                .params
                .iter()
                .map(|param| expected_rust_type(param))
                .collect::<Vec<_>>()
                .join(", ");
            let ret = if callback.returns == "void" {
                String::new()
            } else {
                format!(" -> {}", expected_rust_type(callback.returns))
            };
            return format!("Option<unsafe extern \"C\" fn({params}){ret}>");
        }
        if let Some(inner) = ty.strip_prefix("*const ") {
            let target = if inner == "void" {
                "c_void".to_owned()
            } else {
                expected_rust_type(inner)
            };
            return format!("*const {target}");
        }
        if let Some(inner) = ty.strip_prefix("*mut ") {
            let target = if inner == "void" {
                "c_void".to_owned()
            } else {
                expected_rust_type(inner)
            };
            return format!("*mut {target}");
        }
        if let Some((inner, len)) = crate::type_size::parse_fixed_array(ty) {
            return format!("[{}; {len}]", expected_rust_type(inner));
        }
        match ty {
            "f32" => "f32".to_owned(),
            "f64" => "f64".to_owned(),
            "u8" | "bool" => "u8".to_owned(),
            "i8" => "i8".to_owned(),
            "u16" => "u16".to_owned(),
            "i16" => "i16".to_owned(),
            "u32" => "u32".to_owned(),
            "u64" => "u64".to_owned(),
            "i32" => "i32".to_owned(),
            "i64" => "i64".to_owned(),
            "usize" => "usize".to_owned(),
            "isize" => "isize".to_owned(),
            "void" => "()".to_owned(),
            other => expected_rust_named_type(other),
        }
    }

    fn expected_rust_named_type(ty: &str) -> String {
        format!("Acacia{ty}")
    }
