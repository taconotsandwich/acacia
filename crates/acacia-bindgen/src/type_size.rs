use crate::schema::{FieldDesc, TypeDef, TypeKind, parse_asset_ref};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldSize {
    Fixed(usize),
    PlatformDependent,
}

pub fn primitive_size(ty: &str) -> Option<usize> {
    match ty {
        "f32" | "u32" | "i32" => Some(4),
        "f64" | "u64" | "i64" => Some(8),
        "u16" | "i16" => Some(2),
        "u8" | "bool" => Some(1),
        _ => None,
    }
}

pub fn field_size(ty: &str, all_types: &[TypeDef]) -> FieldSize {
    if let Some((inner, len)) = parse_fixed_array(ty) {
        return match field_size(inner, all_types) {
            FieldSize::Fixed(size) => FieldSize::Fixed(size.saturating_mul(len)),
            FieldSize::PlatformDependent => FieldSize::PlatformDependent,
        };
    }
    if parse_asset_ref(ty).is_some() {
        return FieldSize::Fixed(16);
    }
    if ty.starts_with("*const ") || ty.starts_with("*mut ") || crate::schema::parse_fn_pointer(ty).is_some() {
        return FieldSize::PlatformDependent;
    }
    match primitive_size(ty) {
        Some(n) => FieldSize::Fixed(n),
        None if ty == "usize" => FieldSize::PlatformDependent,
        None => {
            if let Some(t) = all_types.iter().find(|t| t.name == ty) {
                match t.kind {
                    TypeKind::Struct => compute_struct_size(&t.fields, all_types),
                    TypeKind::Enum => FieldSize::Fixed(primitive_size(&t.repr).unwrap_or(4)),
                    TypeKind::Callback => FieldSize::PlatformDependent,
                    TypeKind::Primitive => unreachable!(),
                }
            } else {
                FieldSize::Fixed(0)
            }
        }
    }
}

pub fn compute_struct_size(fields: &[FieldDesc], all_types: &[TypeDef]) -> FieldSize {
    let mut offset = 0usize;
    let mut max_align = 1usize;
    for field in fields {
        let align = field_alignment(&field.ty, all_types);
        let size = match field_size(&field.ty, all_types) {
            FieldSize::Fixed(n) => n,
            FieldSize::PlatformDependent => return FieldSize::PlatformDependent,
        };
        offset = align_to(offset, align);
        offset += size;
        max_align = max_align.max(align);
    }
    if max_align > 1 {
        offset = align_to(offset, max_align);
    }
    FieldSize::Fixed(offset)
}

pub fn field_alignment(ty: &str, all_types: &[TypeDef]) -> usize {
    if let Some((inner, _)) = parse_fixed_array(ty) {
        return field_alignment(inner, all_types);
    }
    if parse_asset_ref(ty).is_some() {
        return 1;
    }
    if ty.starts_with("*const ") || ty.starts_with("*mut ") {
        return 1;
    }
    if let Some(size) = primitive_size(ty) {
        return size;
    }
    if let Some(t) = all_types.iter().find(|t| t.name == ty) {
        match t.kind {
            TypeKind::Struct => t
                .fields
                .iter()
                .map(|f| field_alignment(&f.ty, all_types))
                .max()
                .unwrap_or(1),
            TypeKind::Enum => primitive_size(&t.repr).unwrap_or(4),
            TypeKind::Callback => 1,
            TypeKind::Primitive => primitive_size(&t.name).unwrap_or(1),
        }
    } else {
        1
    }
}

pub fn parse_fixed_array(ty: &str) -> Option<(&str, usize)> {
    let body = ty.strip_prefix('[')?.strip_suffix(']')?;
    let (inner, len) = body.split_once(';')?;
    let len = len.trim().parse::<usize>().ok()?;
    Some((inner.trim(), len))
}

fn align_to(offset: usize, align: usize) -> usize {
    if align <= 1 {
        offset
    } else {
        offset.div_ceil(align) * align
    }
}

pub fn to_snake_case(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut prev: Option<char> = None;
    while let Some(ch) = chars.next() {
        let next = chars.peek().copied();
        if ch.is_uppercase()
            && let Some(prev_ch) = prev
            && (!prev_ch.is_uppercase() || next.is_some_and(char::is_lowercase))
        {
            result.push('_');
        }
        result.extend(ch.to_lowercase());
        prev = Some(ch);
    }
    result
}

pub(crate) fn pascal_case_on(name: &str, separators: &[char]) -> String {
    let mut out = String::with_capacity(name.len());
    for word in name.split(separators) {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

pub fn to_screaming_snake_case(s: &str) -> String {
    to_snake_case(s).to_uppercase()
}

#[cfg(test)]
#[path = "tests/type_size/mod.rs"]
mod tests;
