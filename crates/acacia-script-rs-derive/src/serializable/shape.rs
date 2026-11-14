//! The one field-type rule a derive can see without type information: the managed generator
//! stores no array or list directly inside an array or list.

use quote::ToTokens;
use syn::{GenericArgument, PathArguments, Type};

/// The first list type within `ty` whose element is itself a list, written as source, or
/// `None`. An `Option` or `Box` around the element does not hide the inner list.
pub fn nested_list(ty: &Type) -> Option<String> {
    if let Some(element) = list_element(ty)
        && list_element(peeled(element)).is_some()
    {
        return Some(written(ty));
    }
    type_arguments(ty).find_map(nested_list)
}

/// The element of a `Vec`, an array or a slice.
fn list_element(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Array(array) => Some(&array.elem),
        Type::Slice(slice) => Some(&slice.elem),
        Type::Group(group) => list_element(&group.elem),
        Type::Paren(paren) => list_element(&paren.elem),
        Type::Path(path) => {
            let segment = path.path.segments.last()?;
            if segment.ident != "Vec" {
                return None;
            }
            type_arguments(ty).next()
        }
        _ => None,
    }
}

/// `ty` without the `Option` and `Box` wrappers around it.
fn peeled(ty: &Type) -> &Type {
    let Type::Path(path) = ty else {
        return ty;
    };
    match path.path.segments.last() {
        Some(segment) if segment.ident == "Option" || segment.ident == "Box" => {
            type_arguments(ty).next().map_or(ty, peeled)
        }
        _ => ty,
    }
}

/// The types a type is built from: generic arguments, or an array, slice, reference or
/// tuple's element types.
fn type_arguments(ty: &Type) -> Box<dyn Iterator<Item = &Type> + '_> {
    match ty {
        Type::Path(path) => Box::new(path.path.segments.iter().flat_map(|segment| {
            let arguments: Vec<&Type> = match &segment.arguments {
                PathArguments::AngleBracketed(arguments) => arguments
                    .args
                    .iter()
                    .filter_map(|argument| match argument {
                        GenericArgument::Type(ty) => Some(ty),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            arguments
        })),
        Type::Array(array) => Box::new(core::iter::once(&*array.elem)),
        Type::Slice(slice) => Box::new(core::iter::once(&*slice.elem)),
        Type::Reference(reference) => Box::new(core::iter::once(&*reference.elem)),
        Type::Group(group) => Box::new(core::iter::once(&*group.elem)),
        Type::Paren(paren) => Box::new(core::iter::once(&*paren.elem)),
        Type::Tuple(tuple) => Box::new(tuple.elems.iter()),
        _ => Box::new(core::iter::empty()),
    }
}

/// A type as it reads in source: `Vec<Vec<i32>>`, without the token spacing.
pub fn written(ty: &Type) -> String {
    let spaced = ty.to_token_stream().to_string();
    let mut text = String::with_capacity(spaced.len());
    let mut characters = spaced.chars().peekable();
    while let Some(character) = characters.next() {
        let previous = text.chars().last();
        let next = characters.peek().copied();
        let tight = matches!(previous, Some('<' | ':' | '[' | '&'))
            || matches!(next, Some('<' | '>' | ':' | ',' | ']' | ';'));
        if character != ' ' || !tight {
            text.push(character);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{nested_list, written};

    fn ty(source: &str) -> syn::Type {
        syn::parse_str(source).expect("type")
    }

    #[test]
    fn a_list_inside_a_list_is_found_where_it_sits() {
        assert_eq!(
            nested_list(&ty("Vec<Vec<i32>>")),
            Some(String::from("Vec<Vec<i32>>"))
        );
        assert_eq!(
            nested_list(&ty("Vec<Option<[u8; 4]>>")),
            Some(String::from("Vec<Option<[u8; 4]>>"))
        );
        assert_eq!(
            nested_list(&ty("BTreeMap<String, Vec<Vec<f32>>>")),
            Some(String::from("Vec<Vec<f32>>"))
        );
        assert_eq!(
            nested_list(&ty("Option<Vec<Box<Vec<i32>>>>")),
            Some(String::from("Vec<Box<Vec<i32>>>"))
        );
    }

    #[test]
    fn other_nesting_is_left_to_the_codecs() {
        assert_eq!(nested_list(&ty("Vec<BTreeMap<String, Vec<i32>>>")), None);
        assert_eq!(nested_list(&ty("Vec<Option<i32>>")), None);
        assert_eq!(nested_list(&ty("BTreeMap<String, Vec<i32>>")), None);
    }

    #[test]
    fn written_types_drop_the_token_spacing() {
        assert_eq!(
            written(&ty("std::collections::BTreeMap<String, Vec<i32>>")),
            "std::collections::BTreeMap<String, Vec<i32>>"
        );
        assert_eq!(written(&ty("[Vec<u8>; 2]")), "[Vec<u8>; 2]");
    }
}
