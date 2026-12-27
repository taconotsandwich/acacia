use std::fmt::Write as _;

use crate::loader::ApiModel;
use crate::schema::{TypeKind, parse_asset_ref, parse_fn_pointer};
use crate::type_size::{FieldSize, field_alignment, field_size, parse_fixed_array, primitive_size};

pub(super) fn rust_helper_return_type(model: &ApiModel, ty: &str) -> String {
    if is_callback(model, ty) {
        return "u32".into();
    }
    if ty == "void" {
        return "()".to_string();
    }
    if let Some((_, _, field_ty)) = single_field_struct_return(model, ty) {
        return rust_type(field_ty);
    }
    if let Some(def) = model
        .types
        .iter()
        .find(|candidate| candidate.name == ty && candidate.kind == TypeKind::Enum)
    {
        return rust_scalar_type(&def.repr).to_string();
    }
    rust_type(ty)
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
    Some((rust_named_type(ty), field.name.as_str(), field.ty.as_str()))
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

pub(super) fn rust_type(ty: &str) -> String {
    if parse_asset_ref(ty).is_some() {
        return "AcaciaAssetRef".to_string();
    }
    if let Some(callback) = parse_fn_pointer(ty) {
        let params: Vec<String> = callback.params.iter().map(|param| rust_type(param)).collect();
        let ret = if callback.returns == "void" {
            String::new()
        } else {
            format!(" -> {}", rust_type(callback.returns))
        };
        return format!("Option<unsafe extern \"C\" fn({}){ret}>", params.join(", "));
    }
    if let Some(inner) = ty.strip_prefix("*const ") {
        let target = if inner == "void" {
            "c_void".to_string()
        } else {
            rust_type(inner)
        };
        return format!("*const {target}");
    }
    if let Some(inner) = ty.strip_prefix("*mut ") {
        let target = if inner == "void" {
            "c_void".to_string()
        } else {
            rust_type(inner)
        };
        return format!("*mut {target}");
    }
    if let Some((inner, len)) = parse_fixed_array(ty) {
        return format!("[{}; {len}]", rust_type(inner));
    }
    if let Some(scalar) = rust_scalar_type_opt(ty) {
        return scalar.to_string();
    }
    rust_named_type(ty)
}

pub(super) fn rust_scalar_type(ty: &str) -> &'static str {
    rust_scalar_type_opt(ty).unwrap_or("i32")
}

fn rust_scalar_type_opt(ty: &str) -> Option<&'static str> {
    match ty {
        "f32" => Some("f32"),
        "f64" => Some("f64"),
        "u8" | "bool" => Some("u8"),
        "i8" => Some("i8"),
        "u16" => Some("u16"),
        "i16" => Some("i16"),
        "u32" => Some("u32"),
        "u64" => Some("u64"),
        "i32" => Some("i32"),
        "i64" => Some("i64"),
        "usize" => Some("usize"),
        "isize" => Some("isize"),
        "void" => Some("()"),
        _ => None,
    }
}

pub(super) fn rust_named_type(ty: &str) -> String {
    format!("Acacia{ty}")
}

pub(super) fn rust_ident(name: &str) -> String {
    match name {
        "as" | "async" | "await" | "break" | "const" | "continue" | "crate" | "dyn" | "else" | "enum" | "extern"
        | "false" | "fn" | "for" | "gen" | "if" | "impl" | "in" | "let" | "loop" | "match" | "mod" | "move" | "mut"
        | "pub" | "ref" | "return" | "self" | "Self" | "static" | "struct" | "super" | "trait" | "true" | "type"
        | "unsafe" | "use" | "where" | "while" | "abstract" | "become" | "box" | "do" | "final" | "macro"
        | "override" | "priv" | "try" | "typeof" | "unsized" | "virtual" | "yield" => format!("r#{name}"),
        _ => name.to_string(),
    }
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
    if parse_asset_ref(base).is_some() || rust_scalar_type_opt(base).is_some() {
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
