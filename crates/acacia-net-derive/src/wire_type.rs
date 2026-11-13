//! How an RPC signature names a Rust type, exactly as the C# generator names
//! the matching C# type. Primitives, `String`, the glam float vectors, `Vec`,
//! `Option` and `Box` are named here; any other type contributes its
//! `NetWire::SIGNATURE`, which `#[derive(NetWire)]` or `acacia_net` supplies.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{GenericArgument, Ident, PathArguments, Type, TypePath};

/// One piece of a signature: known text, or a type's `NetWire::SIGNATURE`.
pub enum Fragment {
    Text(String),
    Trait(Box<Type>),
}

/// The repeat of the struct being derived, as a field inside it names it.
pub const BACK_REFERENCE: &str = "back<0>";

/// Appends how `ty` goes in a signature to `out`. Inside the struct `owner`,
/// a field that holds `owner` again through a `Vec` or `Option` (`indirect`)
/// names it [`BACK_REFERENCE`].
pub fn wire_type(
    ty: &Type,
    owner: Option<&Ident>,
    indirect: bool,
    out: &mut Vec<Fragment>,
) -> syn::Result<()> {
    let Type::Path(TypePath {
        qself: None, path, ..
    }) = ty
    else {
        return Err(syn::Error::new_spanned(
            ty,
            "RPC arguments must be owned postcard values",
        ));
    };
    let last = path.segments.last().unwrap();
    let name = last.ident.to_string();
    let names_owner = path.segments.len() == 1
        && last.arguments.is_empty()
        && (name == "Self" || owner.is_some_and(|owner| last.ident == *owner));
    if names_owner && owner.is_some() {
        if !indirect {
            return Err(syn::Error::new_spanned(
                ty,
                "a struct can hold its own type only through a Vec or Option",
            ));
        }
        out.push(Fragment::Text(BACK_REFERENCE.into()));
        return Ok(());
    }
    let text = match name.as_str() {
        "u8" | "i8" | "u16" | "i16" | "u32" | "i32" | "u64" | "i64" | "f32" | "f64" | "bool" => {
            name.clone()
        }
        "String" => "string".into(),
        "Vec2" => "vector2".into(),
        "Vec3" => "vector3".into(),
        "Vec4" => "vector4".into(),
        "Quat" => "quaternion".into(),
        "Box" => return wire_type(element(ty, &last.arguments)?, owner, indirect, out),
        "Vec" | "Option" => {
            let element = element(ty, &last.arguments)?;
            if name == "Vec" && is_named(element, "Vec") {
                return Err(syn::Error::new_spanned(
                    ty,
                    "a Vec directly inside a Vec cannot be sent; wrap the inner Vec in a struct",
                ));
            }
            out.push(Fragment::Text(
                if name == "Vec" { "seq<" } else { "option<" }.into(),
            ));
            wire_type(element, owner, true, out)?;
            out.push(Fragment::Text(">".into()));
            return Ok(());
        }
        _ => {
            out.push(Fragment::Trait(Box::new(ty.clone())));
            return Ok(());
        }
    };
    out.push(Fragment::Text(text));
    Ok(())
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

/// The `&[WireSignature]` the fragments spell, adjacent text joined.
pub fn parts(fragments: &[Fragment]) -> TokenStream {
    let mut items = Vec::new();
    let mut text = String::new();
    for fragment in fragments {
        match fragment {
            Fragment::Text(piece) => text.push_str(piece),
            Fragment::Trait(ty) => {
                if !text.is_empty() {
                    items.push(quote!(::acacia_net::rpc::wire::WireSignature::Text(#text)));
                    text.clear();
                }
                items.push(quote!(<#ty as ::acacia_net::rpc::wire::NetWire>::SIGNATURE));
            }
        }
    }
    if !text.is_empty() {
        items.push(quote!(::acacia_net::rpc::wire::WireSignature::Text(#text)));
    }
    quote!(&[#(#items),*])
}
