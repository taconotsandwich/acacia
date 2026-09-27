use super::{ffi_rust_type, rust_ffi_name};
use crate::{
    loader::ApiModel,
    schema::{TypeDef, TypeKind},
};
use std::fmt::Write as _;

pub(super) fn contains_callback<'a>(
    mut name: &'a str,
    types: &'a [crate::schema::TypeDef],
    seen: &mut Vec<&'a str>,
) -> bool {
    while let Some((element, _)) = crate::type_size::parse_fixed_array(name) {
        name = element;
    }
    if seen.contains(&name) {
        return false;
    }
    let Some(ty) = types.iter().find(|ty| ty.name == name) else {
        return false;
    };
    if ty.kind == TypeKind::Callback {
        return true;
    }
    seen.push(name);
    ty.fields
        .iter()
        .any(|field| contains_callback(&field.ty, types, seen))
}

pub(super) fn emit_type(ty: &TypeDef, model: &ApiModel, out: &mut String) {
    let parameters = ty
        .fields
        .iter()
        .map(|field| ffi_rust_type(&field.ty, &model.types))
        .collect::<Vec<_>>()
        .join(", ");
    let result = if ty.returns == "void" {
        String::new()
    } else {
        format!(" -> {}", ffi_rust_type(&ty.returns, &model.types))
    };
    writeln!(
        out,
        "pub type {} = Option<unsafe extern \"C\" fn({parameters}){result}>;\n",
        rust_ffi_name(&ty.name)
    )
    .unwrap();
}
