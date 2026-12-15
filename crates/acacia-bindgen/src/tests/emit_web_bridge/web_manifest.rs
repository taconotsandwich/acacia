    use crate::api_sources;

    #[test]
    fn every_browser_descriptor_has_one_exact_c_and_javascript_bridge() {
        let model = ApiModel::load_workspace(&api_sources::workspace_root()).unwrap();
        let c = emit_web_bridge_c(&model);
        let javascript = emit_web_bridge_js(&model);

        let errors = validate_web_model(&model, &c, &javascript);

        assert!(
            errors.is_empty(),
            "web descriptor drift:\n{}",
            errors.join("\n")
        );
    }

    #[test]
    fn web_descriptor_validator_rejects_missing_bridge_outputs() {
        let model = ApiModel::load_workspace(&api_sources::workspace_root()).unwrap();
        let function = model
            .functions
            .iter()
            .find(|function| is_generic_web_bridged_function(function))
            .expect("negative-control web function must exist");
        let signature = expected_c_signature(function);
        let c_marker = format!("EMSCRIPTEN_KEEPALIVE {signature} {{");
        let js_marker = format!("  \"{}\": {{", function.name);
        let c = emit_web_bridge_c(&model).replacen(&c_marker, "", 1);
        let javascript = emit_web_bridge_js(&model).replacen(&js_marker, "", 1);

        let errors = validate_web_model(&model, &c, &javascript);

        assert_eq!(
            errors,
            [
                format!(
                    "{} C bridge count is 0, expected 1",
                    function.name
                ),
                format!(
                    "{} JavaScript bridge count is 0, expected 1",
                    function.name
                ),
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
        c: &str,
        javascript: &str,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        for ty in &model.types {
            if ty.kind == crate::schema::TypeKind::Struct {
                validate_c_struct(ty, c, &mut errors);
            }
        }
        for function in &model.functions {
            if is_hand_bridged_web_function(function) {
                continue;
            }
            let c_marker =
                format!("EMSCRIPTEN_KEEPALIVE {} {{", expected_c_signature(function));
            let c_count = c.matches(&c_marker).count();
            let js_marker = format!("  \"{}\": {{", function.name);
            let js_count = javascript.matches(&js_marker).count();
            if is_generic_web_bridged_function(function) {
                if c_count != 1 {
                    errors.push(format!(
                        "{} C bridge count is {c_count}, expected 1",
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
                if c_count != 0 {
                    errors.push(format!(
                        "{} non-browser/alias C bridge count is {c_count}, expected 0",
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

    fn validate_c_struct(ty: &crate::schema::TypeDef, c: &str, errors: &mut Vec<String>) {
        let c_name = expected_named_type(&ty.name);
        let declaration = format!("typedef struct {c_name} {{");
        let declarations = c.match_indices(&declaration).collect::<Vec<_>>();
        if declarations.len() != 1 {
            errors.push(format!("{} C struct declaration is missing or duplicated", ty.name));
            return;
        }
        let body = &c[declarations[0].0..];
        let terminator = format!("}} {c_name};");
        let Some(end) = body.find(&terminator) else {
            errors.push(format!("{} C struct declaration is incomplete", ty.name));
            return;
        };
        let body = &body[..end];
        for field in &ty.fields {
            let declaration = if let Some((inner, len)) = crate::type_size::parse_fixed_array(&field.ty) {
                format!("    {} {}[{len}];", expected_c_type(inner), field.name)
            } else {
                format!("    {} {};", expected_c_type(&field.ty), field.name)
            };
            if body.matches(&declaration).count() != 1 {
                errors.push(format!(
                    "{}.{} C field declaration is missing or duplicated",
                    ty.name, field.name
                ));
            }
        }
    }

    fn expected_c_signature(function: &crate::schema::FunctionDesc) -> String {
        let params = if function.params.is_empty() {
            "void".to_owned()
        } else {
            function
                .params
                .iter()
                .map(|param| crate::emit_c_header::c_declaration(&expected_c_type(&param.ty), &param.name))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "{} {}({params})",
            expected_c_type(&function.returns),
            function.name
        )
    }

    fn expected_c_type(ty: &str) -> String {
        if crate::schema::parse_asset_ref(ty).is_some() {
            return "acacia_asset_ref_t".to_owned();
        }
        if let Some(callback) = crate::schema::parse_fn_pointer(ty) {
            let params = callback
                .params
                .iter()
                .map(|param| expected_c_type(param))
                .collect::<Vec<_>>()
                .join(", ");
            return format!("{} (*)({params})", expected_c_type(callback.returns));
        }
        if let Some(inner) = ty.strip_prefix("*const *const ") {
            return format!("const {}* const*", expected_c_type(inner));
        }
        if let Some(inner) = ty.strip_prefix("*mut *const ") {
            return format!("const {}**", expected_c_type(inner));
        }
        if let Some(inner) = ty.strip_prefix("*const ") {
            return format!("const {}*", expected_c_type(inner));
        }
        if let Some(inner) = ty.strip_prefix("*mut ") {
            return format!("{}*", expected_c_type(inner));
        }
        match ty {
            "f32" => "float".to_owned(),
            "f64" => "double".to_owned(),
            "u8" | "bool" => "uint8_t".to_owned(),
            "u16" => "uint16_t".to_owned(),
            "i16" => "int16_t".to_owned(),
            "u32" => "uint32_t".to_owned(),
            "u64" => "uint64_t".to_owned(),
            "i32" => "int32_t".to_owned(),
            "i64" => "int64_t".to_owned(),
            "usize" => "size_t".to_owned(),
            "void" => "void".to_owned(),
            other => expected_named_type(other),
        }
    }

    fn expected_named_type(ty: &str) -> String {
        let mut name = String::new();
        let mut chars = ty.chars().peekable();
        let mut prev: Option<char> = None;
        while let Some(character) = chars.next() {
            let next = chars.peek().copied();
            if character.is_uppercase()
                && let Some(prev_ch) = prev
                && (!prev_ch.is_uppercase() || next.is_some_and(char::is_lowercase))
            {
                name.push('_');
            }
            name.extend(character.to_lowercase());
            prev = Some(character);
        }
        format!("acacia_{name}_t")
    }
