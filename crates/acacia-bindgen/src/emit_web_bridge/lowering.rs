use std::collections::HashSet;

use crate::loader::ApiModel;
use crate::schema::{FunctionDesc, ParamDesc, TypeKind, parse_fn_pointer};
use crate::type_size::parse_fixed_array;

use super::types::{
    base_type, fixed_type_align, fixed_type_size, is_pointer, is_scalar_for_wasm, js_scalar_type, rust_ident,
    rust_type, single_field_struct_return, web_field_offsets,
};

#[derive(Debug)]
pub(super) struct LoweredParam {
    pub(super) rust_ty: String,
    pub(super) rust_name: String,
    pub(super) js_name: String,
    pub(super) call_arg: String,
    pub(super) js: JsParamSpec,
}

#[derive(Debug)]
pub(super) enum JsParamSpec {
    Scalar {
        ty: String,
    },
    ValuePtr {
        size: usize,
        align: usize,
    },
    Pointer(PointerSpec),
    /// A function pointer, which the bridge refuses: managed code and Rust
    /// keep separate function tables in the browser.
    FnPointer,
}

#[derive(Debug)]
pub(super) struct PointerSpec {
    pub(super) inner: String,
    pub(super) element_size: usize,
    pub(super) align: usize,
    pub(super) mutable: bool,
    pub(super) pointer_depth: usize,
    pub(super) length_param: Option<usize>,
    pub(super) length_multiplier: Option<usize>,
    pub(super) elements_per_count: Option<usize>,
    pub(super) borrows: Vec<BorrowSpec>,
    pub(super) fixed_bytes: Option<usize>,
    pub(super) c_string_array: bool,
    pub(super) string_out: bool,
    pub(super) buffer_release: Option<String>,
    pub(super) unsupported: bool,
}

#[derive(Debug, Clone)]
pub(super) struct BorrowSpec {
    pointer_offset: usize,
    length_offset: Option<usize>,
    size: usize,
    align: usize,
    borrows: Vec<BorrowSpec>,
}

pub(super) fn contains_callback(model: &ApiModel, ty: &str, visited: &mut HashSet<String>) -> bool {
    let base = base_type(ty);
    if let Some((inner, _)) = parse_fixed_array(base) {
        return contains_callback(model, inner, visited);
    }
    let Some(def) = model.types.iter().find(|def| def.name == base) else {
        return false;
    };
    if def.kind == TypeKind::Callback {
        return true;
    }
    if !visited.insert(base.to_owned()) {
        return false;
    }
    def.fields
        .iter()
        .any(|field| contains_callback(model, &field.ty, visited))
}

pub(super) fn borrowed_fields_js(fields: &[BorrowSpec]) -> String {
    let values = fields
        .iter()
        .map(|field| {
            let length = field
                .length_offset
                .map_or_else(|| "null".into(), |offset| offset.to_string());
            format!(
                "{{ pointerOffset: {}, lengthOffset: {length}, size: {}, align: {}, borrows: {} }}",
                field.pointer_offset,
                field.size,
                field.align,
                borrowed_fields_js(&field.borrows)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{values}]")
}

fn offset_borrow(mut borrow: BorrowSpec, offset: usize) -> BorrowSpec {
    borrow.pointer_offset += offset;
    borrow.length_offset = borrow.length_offset.map(|length| length + offset);
    borrow
}

pub(super) fn borrowed_fields(model: &ApiModel, ty: &str) -> Vec<BorrowSpec> {
    if let Some((inner, count)) = parse_fixed_array(ty) {
        let children = borrowed_fields(model, inner);
        if children.is_empty() {
            return Vec::new();
        }
        let stride = fixed_type_size(model, inner).expect("validated inline array layout");
        return (0..count)
            .flat_map(|index| {
                children
                    .iter()
                    .cloned()
                    .map(move |borrow| offset_borrow(borrow, index * stride))
            })
            .collect();
    }
    let Some(def) = model.types.iter().find(|def| def.name == ty) else {
        return Vec::new();
    };
    if def.kind != TypeKind::Struct {
        return Vec::new();
    }
    if !model.contains_inline_borrows(def, &mut HashSet::new()) {
        return Vec::new();
    }
    let inline: Vec<_> = def
        .fields
        .iter()
        .filter(|field| !is_pointer(&field.ty))
        .map(|field| (field, borrowed_fields(model, &field.ty)))
        .filter(|(_, borrows)| !borrows.is_empty())
        .collect();
    if def.web_borrows.is_empty() && inline.is_empty() {
        return Vec::new();
    }
    let fields = web_field_offsets(model, ty).expect("validated borrowed struct layout");
    let mut borrows: Vec<_> = def
        .web_borrows
        .iter()
        .map(|borrow| {
            let (field, pointer_offset) = fields.iter().find(|(field, _)| field.name == borrow.pointer).unwrap();
            let base = field.ty.strip_prefix("*const ").unwrap();
            let length_offset = borrow
                .length
                .as_ref()
                .map(|name| fields.iter().find(|(field, _)| field.name == *name).unwrap().1);
            BorrowSpec {
                pointer_offset: *pointer_offset,
                length_offset,
                size: fixed_type_size(model, base).expect("borrowed type size"),
                align: fixed_type_align(model, base),
                borrows: borrowed_fields(model, base),
            }
        })
        .collect();
    for (field, children) in inline {
        let offset = fields
            .iter()
            .find(|(candidate, _)| candidate.name == field.name)
            .unwrap()
            .1;
        borrows.extend(children.into_iter().map(|borrow| offset_borrow(borrow, offset)));
    }
    borrows
}

pub(super) fn lowered_params(model: &ApiModel, func: &FunctionDesc) -> Vec<LoweredParam> {
    let mut lowered = Vec::with_capacity(func.params.len());
    for (index, param) in func.params.iter().enumerate() {
        let js = lowered_js_param(model, func, index, param);
        let ident = rust_ident(&param.name);
        let (rust_ty, rust_name, js_name, call_arg) = if parse_fn_pointer(&param.ty).is_some() {
            // Function pointers cross to the JS import as a raw table index.
            (
                "usize".to_string(),
                ident.clone(),
                param.name.clone(),
                format!("{ident}.map_or(0usize, |f| f as usize)"),
            )
        } else if is_pointer(&param.ty) {
            (rust_type(&param.ty), ident.clone(), param.name.clone(), ident)
        } else if let Some((_, field_name, field_ty)) = single_field_struct_return(model, &param.ty) {
            let flattened = format!("{}_{}", param.name, field_name);
            (
                rust_type(field_ty),
                rust_ident(&flattened),
                flattened,
                format!("{ident}.{}", rust_ident(field_name)),
            )
        } else if is_scalar_for_wasm(model, &param.ty) {
            (rust_type(&param.ty), ident.clone(), param.name.clone(), ident)
        } else {
            (
                format!("*const {}", rust_type(&param.ty)),
                ident.clone(),
                param.name.clone(),
                format!("&{ident}"),
            )
        };
        lowered.push(LoweredParam {
            rust_ty,
            rust_name,
            js_name,
            call_arg,
            js,
        });
    }
    lowered
}

pub(super) fn lowered_js_param(model: &ApiModel, func: &FunctionDesc, index: usize, param: &ParamDesc) -> JsParamSpec {
    // The address of a Rust allocation that managed code only holds and hands back: there is
    // nothing to copy, and it means nothing but unchanged.
    if parse_fn_pointer(&param.ty).is_some() {
        return JsParamSpec::FnPointer;
    }
    if matches!(param.ty.as_str(), "*const void" | "*mut void") {
        return JsParamSpec::Scalar {
            ty: js_scalar_type(model, &param.ty),
        };
    }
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

pub(super) fn pointer_spec(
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
            "acacia_ui_element_get_text" | "acacia_ui_element_get_attribute" | "acacia_ui_element_get_style"
        );
    let length_param = if param.web_single_value || param.web_fixed_elements.is_some() {
        None
    } else if string_out || param.web_buffer_release.is_some() {
        string_output_length_param_index(func, index)
    } else {
        length_param_index(func, index)
    };
    let fixed_bytes = param
        .web_fixed_elements
        .map(|elements| elements * element_size)
        .or_else(|| {
            length_param
                .is_none()
                .then(|| fixed_bytes_for_pointer(param, base))
                .flatten()
        });
    let length_multiplier = param.web_length_multiplier.as_ref().map(|name| {
        func.params
            .iter()
            .position(|candidate| candidate.name == *name)
            .expect("validated web length multiplier")
    });
    let unsupported = pointer_depth > 1 && !c_string_array && !string_out && param.web_buffer_release.is_none();
    let borrows = borrowed_fields(model, base);
    let unsupported = unsupported || (mutable && !borrows.is_empty());
    Some(PointerSpec {
        inner: base.to_string(),
        element_size,
        align,
        mutable,
        pointer_depth,
        length_param,
        length_multiplier,
        elements_per_count: param.web_elements_per_count,
        borrows,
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

/// The parameter holding a pointer's element count: the one it declares, else the length
/// right after it. Without either the pointer addresses one value.
pub(crate) fn length_param_index(func: &FunctionDesc, index: usize) -> Option<usize> {
    match &func.params[index].web_length {
        Some(name) => func.params.iter().position(|candidate| candidate.name == *name),
        None => func
            .params
            .get(index + 1)
            .is_some_and(is_length_param)
            .then_some(index + 1),
    }
}

/// The length a pointer could be meant to pair with when its signature cannot say. A pointer
/// is one value only if every length before it already has its own buffer and none follows;
/// anything else must declare its extent, because no name or position settles it.
pub(crate) fn undeclared_web_length(func: &FunctionDesc, index: usize) -> Option<&str> {
    let param = &func.params[index];
    let inner = param
        .ty
        .strip_prefix("*const ")
        .or_else(|| param.ty.strip_prefix("*mut "))?;
    let nested = inner.starts_with('*') && !param.ty.starts_with("*const *const u8");
    if param.web_single_value
        || param.web_length.is_some()
        || param.web_fixed_elements.is_some()
        || param.web_buffer_release.is_some()
        || nested
        || base_type(inner) == "void"
        || fixed_bytes_for_pointer(param, base_type(inner)).is_some()
        || length_param_index(func, index).is_some()
    {
        return None;
    }
    let claimed = |length: usize| {
        func.params.iter().enumerate().any(|(owner, candidate)| {
            is_pointer(&candidate.ty)
                && !candidate.web_single_value
                && candidate.web_fixed_elements.is_none()
                && length_param_index(func, owner) == Some(length)
        })
    };
    let (before, after) = func.params.split_at(index);
    before
        .iter()
        .enumerate()
        .find(|(position, candidate)| is_length_param(candidate) && !claimed(*position))
        .map(|(_, candidate)| candidate)
        .or_else(|| after.iter().find(|candidate| is_length_param(candidate)))
        .map(|candidate| candidate.name.as_str())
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

fn is_length_param(param: &ParamDesc) -> bool {
    is_integer_type(&param.ty) && is_length_name(&param.name)
}

fn is_length_name(name: &str) -> bool {
    name == "len"
        || name == "length"
        || name == "count"
        || name == "capacity"
        || name == "cap"
        || name.ends_with("_len")
        || name.ends_with("_length")
        || name.ends_with("_count")
        || name.ends_with("_capacity")
        || name.ends_with("_cap")
}

fn is_integer_type(ty: &str) -> bool {
    matches!(ty, "i16" | "i32" | "u32" | "usize" | "u16" | "u8")
}
