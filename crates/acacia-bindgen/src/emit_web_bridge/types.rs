use std::fmt::Write as _;

use crate::loader::ApiModel;
use crate::schema::{TypeKind, parse_asset_ref, parse_fn_pointer};
use crate::type_size::{FieldSize, field_alignment, field_size, parse_fixed_array, primitive_size, to_snake_case};

pub(super) fn c_helper_return_type(model: &ApiModel, ty: &str) -> String {
    if is_callback(model, ty) {
        return "uint32_t".into();
    }
    if ty == "void" {
        return "void".to_string();
    }
    if let Some((_, _, field_ty)) = single_field_struct_return(model, ty) {
        return c_type(model, field_ty);
    }
    if model
        .types
        .iter()
        .any(|candidate| candidate.name == ty && candidate.kind == TypeKind::Enum)
    {
        return c_scalar_type(
            model
                .types
                .iter()
                .find(|candidate| candidate.name == ty)
                .map(|candidate| candidate.repr.as_str())
                .unwrap_or("i32"),
        )
        .to_string();
    }
    c_type(model, ty)
}

pub(super) fn single_field_struct_return<'a>(model: &'a ApiModel, ty: &'a str) -> Option<(String, &'a str, &'a str)> {
    let def = model.types.iter().find(|candidate| candidate.name == ty)?;
    if def.kind != TypeKind::Struct || def.fields.len() != 1 {
        return None;
    }
    let field = &def.fields[0];
    if !is_scalar_for_wasm(model, &field.ty) {
        return None;
    }
    Some((c_named_type(ty), field.name.as_str(), field.ty.as_str()))
}

pub(super) fn is_scalar_for_wasm(model: &ApiModel, ty: &str) -> bool {
    if primitive_size(ty).is_some() || ty == "usize" || ty == "void" || is_callback(model, ty) {
        return true;
    }
    model
        .types
        .iter()
        .any(|candidate| candidate.name == ty && candidate.kind == TypeKind::Enum)
}

pub(super) fn fixed_type_size(model: &ApiModel, ty: &str) -> Option<usize> {
    if parse_asset_ref(ty).is_some() {
        return Some(16);
    }
    if let Some((inner, len)) = parse_fixed_array(ty) {
        return fixed_type_size(model, inner).map(|size| size.saturating_mul(len));
    }
    match field_size(ty, &model.types) {
        FieldSize::Fixed(size) if size > 0 => Some(size),
        FieldSize::Fixed(_) if ty == "void" => Some(0),
        FieldSize::PlatformDependent if is_pointer(ty) || ty == "usize" || is_callback(model, ty) => Some(4),
        FieldSize::PlatformDependent => {
            let fields = web_field_offsets(model, ty)?;
            let (last, offset) = fields.last()?;
            let end = offset.checked_add(fixed_type_size(model, &last.ty)?)?;
            Some(end.next_multiple_of(fixed_type_align(model, ty)))
        }
        _ => None,
    }
}

pub(super) fn fixed_type_align(model: &ApiModel, ty: &str) -> usize {
    if ty == "usize" || is_pointer(ty) || is_callback(model, ty) {
        return 4;
    }
    if let Some((inner, _)) = parse_fixed_array(ty) {
        return fixed_type_align(model, inner);
    }
    if let Some(def) = model
        .types
        .iter()
        .find(|def| def.name == ty && def.kind == TypeKind::Struct)
    {
        return def
            .fields
            .iter()
            .map(|field| fixed_type_align(model, &field.ty))
            .max()
            .unwrap_or(1);
    }
    field_alignment(ty, &model.types).max(1)
}

pub(super) fn web_field_offsets<'a>(
    model: &'a ApiModel,
    ty: &str,
) -> Option<Vec<(&'a crate::schema::FieldDesc, usize)>> {
    let def = model
        .types
        .iter()
        .find(|def| def.name == ty && def.kind == TypeKind::Struct)?;
    let mut offset = 0usize;
    let mut fields = Vec::with_capacity(def.fields.len());
    for field in &def.fields {
        offset = offset.next_multiple_of(fixed_type_align(model, &field.ty));
        fields.push((field, offset));
        offset = offset.checked_add(fixed_type_size(model, &field.ty)?)?;
    }
    Some(fields)
}

pub(super) fn c_type(model: &ApiModel, ty: &str) -> String {
    if parse_asset_ref(ty).is_some() {
        return "acacia_asset_ref_t".to_string();
    }
    if let Some(callback) = parse_fn_pointer(ty) {
        let params: Vec<String> = callback.params.iter().map(|param| c_type(model, param)).collect();
        return format!("{} (*)({})", c_type(model, callback.returns), params.join(", "));
    }
    if let Some(inner) = ty.strip_prefix("*const *const ") {
        return format!("const {}* const*", c_type(model, inner));
    }
    if let Some(inner) = ty.strip_prefix("*mut *const ") {
        return format!("const {}**", c_type(model, inner));
    }
    if let Some(inner) = ty.strip_prefix("*const ") {
        return format!("const {}*", c_type(model, inner));
    }
    if let Some(inner) = ty.strip_prefix("*mut ") {
        return format!("{}*", c_type(model, inner));
    }
    if let Some((inner, len)) = parse_fixed_array(ty) {
        return format!("{}[{len}]", c_type(model, inner));
    }
    if let Some(scalar) = c_scalar_type_opt(ty) {
        return scalar.to_string();
    }
    if model
        .types
        .iter()
        .any(|candidate| candidate.name == ty && candidate.kind != TypeKind::Primitive)
    {
        return c_named_type(ty);
    }
    c_named_type(ty)
}

pub(super) fn c_scalar_type(ty: &str) -> &'static str {
    c_scalar_type_opt(ty).unwrap_or("int32_t")
}

fn c_scalar_type_opt(ty: &str) -> Option<&'static str> {
    match ty {
        "f32" => Some("float"),
        "f64" => Some("double"),
        "u8" | "bool" => Some("uint8_t"),
        "u16" => Some("uint16_t"),
        "i16" => Some("int16_t"),
        "u32" => Some("uint32_t"),
        "u64" => Some("uint64_t"),
        "i32" => Some("int32_t"),
        "i64" => Some("int64_t"),
        "usize" => Some("size_t"),
        "void" => Some("void"),
        _ => None,
    }
}

pub(super) fn c_named_type(ty: &str) -> String {
    format!("acacia_{}_t", to_snake_case(ty))
}

pub(super) fn js_scalar_type(model: &ApiModel, ty: &str) -> String {
    if let Some((_, _, field_ty)) = single_field_struct_return(model, ty) {
        return js_scalar_type(model, field_ty);
    }
    if let Some(def) = model.types.iter().find(|candidate| candidate.name == ty)
        && def.kind == TypeKind::Enum
    {
        return js_scalar_type(model, &def.repr);
    }
    match ty {
        "u64" => "u64".to_string(),
        "i64" => "i64".to_string(),
        "f32" => "f32".to_string(),
        "f64" => "f64".to_string(),
        "void" => "void".to_string(),
        _ => "i32".to_string(),
    }
}

pub(super) fn is_pointer(ty: &str) -> bool {
    ty.starts_with("*const ") || ty.starts_with("*mut ")
}

fn is_callback(model: &ApiModel, ty: &str) -> bool {
    model
        .types
        .iter()
        .any(|candidate| candidate.name == ty && candidate.kind == TypeKind::Callback)
}

pub(super) fn base_type(ty: &str) -> &str {
    let mut base = ty;
    loop {
        if let Some(inner) = base.strip_prefix("*const ") {
            base = inner;
        } else if let Some(inner) = base.strip_prefix("*mut ") {
            base = inner;
        } else {
            return base;
        }
    }
}

pub(super) fn field_named_base(ty: &str) -> Option<&str> {
    let mut base = base_type(ty);
    if let Some((inner, _)) = parse_fixed_array(base) {
        base = inner;
    }
    if parse_asset_ref(base).is_some() || c_scalar_type_opt(base).is_some() {
        None
    } else {
        Some(base)
    }
}

pub(super) fn js_string(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
