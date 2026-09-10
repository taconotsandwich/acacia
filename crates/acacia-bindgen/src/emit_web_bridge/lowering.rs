#[derive(Debug)]
struct LoweredParam {
    c_ty: String,
    c_name: String,
    call_arg: String,
    js: JsParamSpec,
}

#[derive(Debug)]
enum JsParamSpec {
    Scalar { ty: String },
    ValuePtr { size: usize, align: usize },
    Pointer(PointerSpec),
}

#[derive(Debug)]
struct PointerSpec {
    inner: String,
    element_size: usize,
    align: usize,
    mutable: bool,
    pointer_depth: usize,
    length_param: Option<usize>,
    length_multiplier: Option<usize>,
    byte_slices: Vec<(usize, usize)>,
    fixed_bytes: Option<usize>,
    c_string_array: bool,
    string_out: bool,
    buffer_release: Option<String>,
    unsupported: bool,
}

fn lowered_params(model: &ApiModel, func: &FunctionDesc) -> Vec<LoweredParam> {
    let mut lowered = Vec::with_capacity(func.params.len());
    for (index, param) in func.params.iter().enumerate() {
        let js = lowered_js_param(model, func, index, param);
        let (c_ty, c_name, call_arg) = if is_pointer(&param.ty) {
            (
                c_type(model, &param.ty),
                param.name.clone(),
                param.name.clone(),
            )
        } else if let Some((_, field_name, field_ty)) = single_field_struct_return(model, &param.ty)
        {
            (
                c_type(model, field_ty),
                format!("{}_{}", param.name, field_name),
                format!("{}.{}", param.name, field_name),
            )
        } else if is_scalar_for_wasm(model, &param.ty) {
            (
                c_type(model, &param.ty),
                param.name.clone(),
                param.name.clone(),
            )
        } else {
            (
                format!("const {}*", c_type(model, &param.ty)),
                param.name.clone(),
                format!("&{}", param.name),
            )
        };
        lowered.push(LoweredParam {
            c_ty,
            c_name,
            call_arg,
            js,
        });
    }
    lowered
}

fn lowered_js_param(
    model: &ApiModel,
    func: &FunctionDesc,
    index: usize,
    param: &ParamDesc,
) -> JsParamSpec {
    if let Some(pointer) = pointer_spec(model, func, index, param) {
        return JsParamSpec::Pointer(pointer);
    }
    if let Some((_, _, field_ty)) = single_field_struct_return(model, &param.ty) {
        return JsParamSpec::Scalar {
            ty: js_scalar_type(model, field_ty),
        };
    }
    if is_scalar_for_wasm(model, &param.ty) {
        return JsParamSpec::Scalar {
            ty: js_scalar_type(model, &param.ty),
        };
    }
    let size = fixed_type_size(model, &param.ty).unwrap_or(0);
    let align = fixed_type_align(model, &param.ty);
    JsParamSpec::ValuePtr { size, align }
}

fn pointer_spec(
    model: &ApiModel,
    func: &FunctionDesc,
    index: usize,
    param: &ParamDesc,
) -> Option<PointerSpec> {
    let (mutable, inner) = param
        .ty
        .strip_prefix("*const ")
        .map(|inner| (false, inner))
        .or_else(|| param.ty.strip_prefix("*mut ").map(|inner| (true, inner)))?;
    let pointer_depth = 1 + inner.matches("*const ").count() + inner.matches("*mut ").count();
    let base = base_type(inner);
    let element_size = fixed_type_size(model, base).unwrap_or(4);
    let align = fixed_type_align(model, base);
    let c_string_array = param.ty.starts_with("*const *const u8");
    let string_out = param.ty == "*mut *const u8"
        && matches!(
            func.name.as_str(),
            "acacia_ui_element_get_text"
                | "acacia_ui_element_get_attribute"
                | "acacia_ui_element_get_style"
        );
    let length_param = if param.web_single_value {
        None
    } else if string_out || param.web_buffer_release.is_some() {
        string_output_length_param_index(func, index)
    } else {
        length_param_index(func, index, base)
    };
    let fixed_bytes = length_param
        .is_none()
        .then(|| fixed_bytes_for_pointer(param, base))
        .flatten();
    let length_multiplier = param.web_length_multiplier.as_ref().map(|name| {
        func.params
            .iter()
            .position(|candidate| candidate.name == *name)
            .expect("validated web length multiplier")
    });
    let unsupported =
        pointer_depth > 1 && !c_string_array && !string_out && param.web_buffer_release.is_none();
    let byte_slices = model
        .types
        .iter()
        .find(|def| def.name == base)
        .map(|def| {
            if def.web_byte_slices.is_empty() {
                return Vec::new();
            }
            let fields = web_field_offsets(model, base).expect("web byte-slice struct layout");
            def.web_byte_slices
                .iter()
                .map(|slice| {
                    let pointer = fields
                        .iter()
                        .find(|(field, _)| field.name == slice.pointer)
                        .expect("validated byte-slice pointer")
                        .1;
                    let length = fields
                        .iter()
                        .find(|(field, _)| field.name == slice.length)
                        .expect("validated byte-slice length")
                        .1;
                    (pointer, length)
                })
                .collect()
        })
        .unwrap_or_default();
    let unsupported = unsupported || (mutable && !byte_slices.is_empty());
    Some(PointerSpec {
        inner: base.to_string(),
        element_size,
        align,
        mutable,
        pointer_depth,
        length_param,
        length_multiplier,
        byte_slices,
        fixed_bytes,
        c_string_array,
        string_out,
        buffer_release: param.web_buffer_release.clone(),
        unsupported,
    })
}

fn string_output_length_param_index(func: &FunctionDesc, index: usize) -> Option<usize> {
    let param = &func.params[index];
    let stem = param
        .name
        .strip_suffix("_ptr")
        .or_else(|| param.name.strip_prefix("out_"))
        .unwrap_or(&param.name);
    let candidates = [
        format!("{stem}_len"),
        format!("{stem}_length"),
        "out_len".to_string(),
        "out_length".to_string(),
    ];
    for (candidate_index, candidate) in func.params.iter().enumerate() {
        if candidate_index == index {
            continue;
        }
        let Some(inner) = candidate.ty.strip_prefix("*mut ") else {
            continue;
        };
        if !is_integer_type(inner) {
            continue;
        }
        if candidates.iter().any(|name| name == &candidate.name) {
            return Some(candidate_index);
        }
    }
    None
}

fn length_param_index(func: &FunctionDesc, index: usize, inner: &str) -> Option<usize> {
    let param = &func.params[index];
    if index + 1 < func.params.len() {
        let next = &func.params[index + 1];
        if is_integer_type(&next.ty) && is_length_name(&next.name) {
            return Some(index + 1);
        }
    }
    let stem = param
        .name
        .strip_suffix("_ptr")
        .or_else(|| param.name.strip_suffix("_buf"))
        .or_else(|| param.name.strip_prefix("out_"))
        .unwrap_or(&param.name);
    let candidates = [
        format!("{stem}_len"),
        format!("{stem}_length"),
        format!("{stem}_count"),
        format!("{stem}_capacity"),
        "len".to_string(),
        "length".to_string(),
        "count".to_string(),
        "capacity".to_string(),
        "metadata_count".to_string(),
        "buf_len".to_string(),
        "data_len".to_string(),
        "out_capacity".to_string(),
    ];
    for (candidate_index, candidate) in func.params.iter().enumerate() {
        if candidate_index == index || !is_integer_type(&candidate.ty) {
            continue;
        }
        if candidates.iter().any(|name| name == &candidate.name) {
            return Some(candidate_index);
        }
    }
    if inner == "u8" && param.name.ends_with("_id") {
        return None;
    }
    None
}

fn fixed_bytes_for_pointer(param: &ParamDesc, inner: &str) -> Option<usize> {
    if inner == "u8"
        && (param.name.ends_with("_id")
            || param.name.contains("_id_")
            || param.name.contains("uuid")
            || param.name.contains("document_id")
            || param.name.contains("sprite_id"))
    {
        return Some(16);
    }
    None
}

fn is_length_name(name: &str) -> bool {
    name == "len"
        || name == "length"
        || name == "count"
        || name == "capacity"
        || name.ends_with("_len")
        || name.ends_with("_length")
        || name.ends_with("_count")
        || name.ends_with("_capacity")
}

fn is_integer_type(ty: &str) -> bool {
    matches!(ty, "i32" | "u32" | "usize" | "u16" | "u8")
}
