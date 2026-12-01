    use std::path::PathBuf;

    use crate::api_sources;

    #[test]
    fn every_web_descriptor_has_one_exact_c_and_javascript_bridge() {
        let model = ApiModel::load_workspace(&api_sources::workspace_root()).unwrap();
        let descriptors = load_web_descriptors();
        let c = emit_web_bridge_c(&model);
        let javascript = emit_web_bridge_js(&model);

        let errors = validate_web_descriptors(&descriptors, &c, &javascript);

        assert!(
            errors.is_empty(),
            "web descriptor drift:\n{}",
            errors.join("\n")
        );
    }

    #[test]
    fn web_descriptor_validator_rejects_missing_bridge_outputs() {
        let model = ApiModel::load_workspace(&api_sources::workspace_root()).unwrap();
        let descriptors = load_web_descriptors();
        let function = descriptors
            .iter()
            .flat_map(|descriptor| &descriptor.file.functions)
            .next()
            .expect("negative-control web function must exist");
        let signature = expected_c_signature(function);
        let c_marker = format!("EMSCRIPTEN_KEEPALIVE {signature} {{");
        let js_marker = format!("  \"{}\": {{", function.name);
        let c = emit_web_bridge_c(&model).replacen(&c_marker, "", 1);
        let javascript = emit_web_bridge_js(&model).replacen(&js_marker, "", 1);

        let errors = validate_web_descriptors(&descriptors, &c, &javascript);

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

    struct WebDescriptor {
        path: PathBuf,
        file: crate::schema::ApiFile,
    }

    /// The browser-only descriptors of every registered source, in composed
    /// order -- a domain crate may own one just as the core catalog does.
    fn load_web_descriptors() -> Vec<WebDescriptor> {
        let root = api_sources::workspace_root();
        let paths = api_sources::compose(&api_sources::registered_source_dirs(&root))
            .unwrap()
            .into_iter()
            .filter(|descriptor| descriptor.stem.ends_with("_web"))
            .map(|descriptor| descriptor.path)
            .collect::<Vec<_>>();
        assert!(
            !paths.is_empty(),
            "at least one browser-only descriptor is required"
        );

        paths
            .into_iter()
            .map(|path| {
                let source = std::fs::read_to_string(&path).unwrap();
                let file = toml::from_str(&source).unwrap();
                WebDescriptor { path, file }
            })
            .collect()
    }

    fn validate_web_descriptors(
        descriptors: &[WebDescriptor],
        c: &str,
        javascript: &str,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        for descriptor in descriptors {
            if descriptor.file.functions.is_empty() {
                errors.push(format!(
                    "{} declares no browser functions",
                    descriptor.path.display()
                ));
            }
            for ty in &descriptor.file.types {
                if !ty.skip_csharp {
                    errors.push(format!(
                        "{} type {} must be marked skip_csharp",
                        descriptor.path.display(),
                        ty.name
                    ));
                }
                if ty.kind == crate::schema::TypeKind::Struct {
                    validate_c_struct(ty, c, &mut errors);
                }
            }
            for function in &descriptor.file.functions {
                if !function.skip_csharp {
                    errors.push(format!(
                        "{} function {} must be marked skip_csharp",
                        descriptor.path.display(),
                        function.name
                    ));
                }
                let c_marker =
                    format!("EMSCRIPTEN_KEEPALIVE {} {{", expected_c_signature(function));
                let c_count = c.matches(&c_marker).count();
                if c_count != 1 {
                    errors.push(format!(
                        "{} C bridge count is {c_count}, expected 1",
                        function.name
                    ));
                }
                let js_marker = format!("  \"{}\": {{", function.name);
                let js_count = javascript.matches(&js_marker).count();
                if js_count != 1 {
                    errors.push(format!(
                        "{} JavaScript bridge count is {js_count}, expected 1",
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
            let declaration = format!("    {} {};", expected_c_type(&field.ty), field.name);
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
                .map(|param| format!("{} {}", expected_c_type(&param.ty), param.name))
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
        for (index, character) in ty.chars().enumerate() {
            if index > 0 && character.is_uppercase() {
                name.push('_');
            }
            name.extend(character.to_lowercase());
        }
        format!("acacia_{name}_t")
    }
