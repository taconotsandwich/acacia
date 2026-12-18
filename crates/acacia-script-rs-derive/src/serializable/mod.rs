//! `#[serializable]`: the value-tree codec of a struct, a unit enum or a reference contract,
//! with the rules of the managed `[Serializable]` generator, so one logical type reads and
//! writes the same tree from Rust and C#.
//!
//! A struct stores its fields under their keys in UTF-8 key order, writes `$version` when
//! its version is above 1, reads a missing key as "keep the value", and runs the
//! `SerializationCallbacks` and `Upgradable` hooks it implements. A unit enum stores member
//! names; a reference contract delegates to the implementation a variant holds. Every
//! generated path goes through `acacia_tree` in `paths::SCRIPT_API`.

mod args;
mod field;
mod reference;
mod shape;

use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use syn::spanned::Spanned;

use crate::paths::SCRIPT_API;
pub(crate) use args::StoredField;
use args::{Member, Serializable, Shape};

pub(crate) fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    match Serializable::parse(attr, item) {
        Ok(input) => match &input.shape {
            Shape::Object(fields) => object(&input, fields),
            Shape::Enum(members) => unit_enum(&input, members),
            Shape::Reference(implementations) => reference::contract(&input, implementations),
        },
        Err(error) => error.to_compile_error(),
    }
}

fn tree() -> TokenStream {
    quote!(#SCRIPT_API::acacia_tree)
}

/// The canonical name: the one given, or `<crate>::<Ident>`.
fn canonical_name(input: &Serializable) -> TokenStream {
    match &input.name {
        Some(name) => quote!(#name),
        None => {
            let ident = input.ident.to_string();
            quote!(::core::concat!(::core::env!("CARGO_CRATE_NAME"), "::", #ident))
        }
    }
}

fn object(input: &Serializable, fields: &[StoredField]) -> TokenStream {
    let item = &input.item;
    let codec = object_codec(&ObjectCodec {
        ident: &input.ident,
        name: canonical_name(input),
        former_names: &input.former_names,
        version: input.version,
        fields,
    });
    let field = field::object(&input.ident, fields);
    quote! {
        #item

        #codec

        #field
    }
}

/// What the codec of a struct is built from.
pub(crate) struct ObjectCodec<'a> {
    pub ident: &'a syn::Ident,
    /// The canonical name, as an expression of type `&'static str`.
    pub name: TokenStream,
    pub former_names: &'a [syn::LitStr],
    pub version: Option<i32>,
    /// The stored fields, in UTF-8 key order.
    pub fields: &'a [StoredField],
}

/// The `TreeObject` impl and the codec of a struct, shared by `#[serializable]` and
/// `#[data]`.
pub(crate) fn object_codec(codec: &ObjectCodec<'_>) -> TokenStream {
    let tree = tree();
    let ObjectCodec {
        ident,
        name,
        former_names: former_type_names,
        version,
        fields,
    } = codec;
    let version = version.map(|value| quote!(const VERSION: ::core::primitive::i32 = #value;));
    let writes = fields.iter().map(write_field);
    let reads = fields.iter().map(read_field);
    let keys = fields.iter().map(|field| &field.key);
    let field_schemas = fields.iter().map(|field| {
        let key = &field.key;
        let ty = &field.ty;
        quote!((#key, ::core::stringify!(#ty)))
    });
    let known = fields.iter().flat_map(|field| {
        let key = &field.key;
        let former = &field.former_names;
        core::iter::once(quote!(#key)).chain(former.iter().map(|name| quote!(#name)))
    });
    quote! {
        const _: () = {
            use #tree::__private::{
                CallbacksFallback as _, CallbacksSlot as _, UpgradeFallback as _, UpgradeSlot as _,
            };

            #tree::object_codec!(#ident);

            impl #tree::TreeObject for #ident {
                const NAME: &'static ::core::primitive::str = #name;
                const FORMER_NAMES: &'static [&'static ::core::primitive::str] =
                    &[#(#former_type_names),*];
                #version
                const KEYS: &'static [&'static ::core::primitive::str] = &[#(#keys),*];
                const FIELDS: &'static [(&'static ::core::primitive::str, &'static ::core::primitive::str)] =
                    &[#(#field_schemas),*];

                fn write_fields(
                    &mut self,
                    __acacia_writer: &mut #tree::TreeWriter,
                ) -> ::core::result::Result<#tree::Table, #tree::TreeError> {
                    let __acacia_probe = &#tree::__private::Probe::<Self>(
                        #tree::__private::PhantomData,
                    );
                    __acacia_probe.before_save(self);
                    let mut __acacia_table = #tree::Table::new();
                    #tree::version(&mut __acacia_table, <Self as #tree::TreeObject>::VERSION);
                    __acacia_writer.enter()?;
                    #(#writes)*
                    __acacia_writer.exit();
                    ::core::result::Result::Ok(__acacia_table)
                }

                fn read_fields<'__acacia>(
                    &mut self,
                    __acacia_reader: &mut #tree::TreeReader<'__acacia>,
                    __acacia_table: &'__acacia #tree::Table,
                    __acacia_reserved: ::core::primitive::usize,
                ) -> ::core::result::Result<(), #tree::TreeError> {
                    let __acacia_probe = &#tree::__private::Probe::<Self>(
                        #tree::__private::PhantomData,
                    );
                    let ::core::option::Option::Some(__acacia_stored) = __acacia_reader
                        .version(__acacia_table, <Self as #tree::TreeObject>::VERSION)?
                    else {
                        return ::core::result::Result::Ok(());
                    };
                    #[allow(unused_mut)]
                    let mut __acacia_found = __acacia_reserved;
                    #(#reads)*
                    __acacia_probe.finish(
                        __acacia_reader,
                        self,
                        __acacia_stored,
                        __acacia_table,
                        __acacia_found,
                        &[#(#known),*],
                        __acacia_reserved != 0,
                    )?;
                    __acacia_probe.after_load(self);
                    ::core::result::Result::Ok(())
                }
            }
        };
    }
}

/// The write of one field. The field type is named in the call, so a type with no codec is
/// reported at the field.
fn write_field(field: &StoredField) -> TokenStream {
    let tree = tree();
    let StoredField { ident, key, ty, .. } = field;
    if field.via_serde {
        quote! {
            #tree::via_serde::write_field::<#ty>(
                __acacia_writer, &mut __acacia_table, #key, &self.#ident,
            )?;
        }
    } else {
        quote! {
            __acacia_writer.field::<#ty>(&mut __acacia_table, #key, &mut self.#ident)?;
        }
    }
}

/// The read of one field, through the probe that makes it upgradable or not.
fn read_field(field: &StoredField) -> TokenStream {
    let StoredField {
        ident,
        key,
        ty,
        former_names,
        ..
    } = field;
    let method = if field.via_serde {
        quote_spanned!(ty.span()=> serde_field)
    } else {
        quote_spanned!(ty.span()=> field)
    };
    quote! {
        __acacia_probe.#method::<#ty>(
            __acacia_reader,
            __acacia_table,
            &mut __acacia_found,
            #key,
            &[#(#former_names),*],
            &mut self.#ident,
        )?;
    }
}

fn unit_enum(input: &Serializable, members: &[Member]) -> TokenStream {
    let tree = tree();
    let item = &input.item;
    let ident = &input.ident;
    let type_name = match &input.name {
        Some(name) => quote!(#tree::simple_name(#name)),
        None => {
            let ident = ident.to_string();
            quote!(#ident)
        }
    };
    let variants: Vec<&syn::Ident> = members.iter().map(|member| &member.ident).collect();
    let names: Vec<String> = variants.iter().map(ToString::to_string).collect();
    let field = field::unit_enum(ident, &names);
    let former = members.iter().flat_map(|member| {
        let current = member.ident.to_string();
        member.former_names.iter().map(move |old| quote!((#old, #current)))
    });
    quote! {
        #item

        const _: () = {
            impl #tree::TreeEnum for #ident {
                const TYPE_NAME: &'static ::core::primitive::str = #type_name;
                const MEMBERS: &'static [(&'static ::core::primitive::str, ::core::primitive::i64, Self)] =
                    &[#((#names, Self::#variants as ::core::primitive::i64, Self::#variants)),*];
                const FORMER: &'static [(&'static ::core::primitive::str, &'static ::core::primitive::str)] =
                    &[#(#former),*];

                fn name(self) -> &'static ::core::primitive::str {
                    match self {
                        #(Self::#variants => #names,)*
                    }
                }
            }

            #tree::enum_codec!(#ident);
        };

        #field
    }
}

#[cfg(test)]
#[path = "../tests/serializable/mod.rs"]
mod tests;
