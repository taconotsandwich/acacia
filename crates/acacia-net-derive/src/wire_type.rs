//! How an RPC signature names a Rust type, exactly as the C# generator names
//! the matching C# type. Primitives, `String`, the glam float vectors, `Vec`,
//! `Option` and `Box` are named here; any other type contributes its
//! `NetWire::SHAPE`, which `#[derive(NetWire)]` or `acacia_net` supplies.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{GenericArgument, PathArguments, Type, TypePath};

/// The `&'static WireShape` that names `ty` at the struct level `level`.
pub fn wire_shape(ty: &Type, level: &TokenStream) -> syn::Result<TokenStream> {
    let Type::Path(TypePath {
        qself: None, path, ..
    }) = ty
    else {
        return Err(syn::Error::new_spanned(
            ty,
            "RPC arguments must be owned postcard values",
        ));
    };
    let wire = quote!(::acacia_net::rpc::wire);
    let last = path.segments.last().unwrap();
    let name = last.ident.to_string();
    let text = match name.as_str() {
        "u8" | "i8" | "u16" | "i16" | "u32" | "i32" | "u64" | "i64" | "f32" | "f64" | "bool" => {
            name.clone()
        }
        "String" => "string".into(),
        "Vec2" => "vector2".into(),
        "Vec3" => "vector3".into(),
        "Vec4" => "vector4".into(),
        "Quat" => "quaternion".into(),
        "Box" => return wire_shape(element(ty, &last.arguments)?, level),
        "Vec" | "Option" => {
            let element = element(ty, &last.arguments)?;
            if name == "Vec" && is_named(element, "Vec") {
                return Err(syn::Error::new_spanned(
                    ty,
                    "a Vec directly inside a Vec cannot be sent; wrap the inner Vec in a struct",
                ));
            }
            let element = wire_shape(element, level)?;
            return Ok(if name == "Vec" {
                quote!(&#wire::WireShape::Seq(#element))
            } else {
                quote!(&#wire::WireShape::Option(#element))
            });
        }
        _ => return Ok(quote!(<#ty as #wire::NetWire<#level>>::SHAPE)),
    };
    Ok(quote!(&#wire::WireShape::Text(#text)))
}

fn element<'a>(ty: &Type, arguments: &'a PathArguments) -> syn::Result<&'a Type> {
    if let PathArguments::AngleBracketed(arguments) = arguments
        && arguments.args.len() == 1
        && let Some(GenericArgument::Type(element)) = arguments.args.first()
    {
        return Ok(element);
    }
    Err(syn::Error::new_spanned(ty, "expected one RPC element type"))
}

fn is_named(ty: &Type, name: &str) -> bool {
    matches!(ty, Type::Path(path) if path.path.segments.last().is_some_and(|last| last.ident == name))
}
