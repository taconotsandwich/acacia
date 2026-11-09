#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{ItemFn, ItemStruct, parse_macro_input};

mod parse;

#[proc_macro_attribute]
pub fn acacia_test(args: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as parse::Options);
    let item = parse_macro_input!(item as ItemStruct);
    expand(args, item)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand(options: parse::Options, mut item: ItemStruct) -> syn::Result<proc_macro2::TokenStream> {
    if !item.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &item.generics,
            "test cases must be concrete types",
        ));
    }
    let mut cases = Vec::new();
    let mut covers = Vec::new();
    let mut retained = Vec::new();
    for attr in item.attrs.drain(..) {
        if attr.path().is_ident("test_case") {
            cases.push(attr.parse_args::<parse::Case>()?);
        } else if attr.path().is_ident("covers") {
            covers.push(attr.parse_args::<syn::LitStr>()?);
        } else {
            retained.push(attr);
        }
    }
    item.attrs = retained;
    let ident = &item.ident;
    let configs = options.emit();
    let cases = if cases.is_empty() {
        vec![None]
    } else {
        cases.into_iter().map(Some).collect()
    };
    let mut builders = Vec::new();
    for (index, case) in cases.into_iter().enumerate() {
        let build = format_ident!("__acacia_test_build_{index}");
        let registration = format_ident!("__ACACIA_TEST_{index}");
        let (suffix, names, values) = match case {
            None => (String::new(), Vec::new(), Vec::new()),
            Some(case) => {
                let fields = match &item.fields {
                    syn::Fields::Named(fields) => fields,
                    _ => {
                        return Err(syn::Error::new_spanned(
                            &item,
                            "parameterized cases require named fields",
                        ));
                    }
                };
                for (name, _) in &case.fields {
                    if !fields
                        .named
                        .iter()
                        .any(|field| field.ident.as_ref() == Some(name))
                    {
                        return Err(syn::Error::new_spanned(
                            name,
                            "parameter does not name a case field",
                        ));
                    }
                }
                let (names, values): (Vec<_>, Vec<_>) = case.fields.into_iter().unzip();
                (format!("[{}]", case.name.value()), names, values)
            }
        };
        let parameter_keys: Vec<String> = names.iter().map(ToString::to_string).collect();
        let parameter_types: Vec<_> = names
            .iter()
            .map(|name| {
                &item
                    .fields
                    .iter()
                    .find(|field| field.ident.as_ref() == Some(name))
                    .unwrap()
                    .ty
            })
            .collect();
        builders.push(quote! {
            fn #build() -> ::acacia_test::native::TestRegistration {
                let mut options = ::acacia_test::TestOptions::default();
                #configs
                let mut parameters = ::acacia_test::native::__private::serde_json::Map::new();
                #(
                    parameters.insert(
                        #parameter_keys.to_string(),
                        {
                            let value: #parameter_types = const { #values };
                            ::acacia_test::native::__private::parameter(value)
                        },
                    );
                )*
                let descriptor = ::acacia_test::native::registration_descriptor(
                    concat!(module_path!(), "::", stringify!(#ident), #suffix),
                    concat!(stringify!(#ident), #suffix),
                    file!(), line!(), options,
                    &[#(#covers),*], parameters,
                );
                ::acacia_test::native::TestRegistration {
                    descriptor,
                    create: || {
                        #[allow(unused_mut)]
                        let mut case = <#ident as ::core::default::Default>::default();
                        #(case.#names = const { #values };)*
                        ::std::boxed::Box::new(case)
                    },
                }
            }
            #[::acacia_test::native::__private::linkme::distributed_slice(
                ::acacia_test::native::TEST_REGISTRATIONS
            )]
            #[linkme(crate = ::acacia_test::native::__private::linkme)]
            static #registration: fn() -> ::acacia_test::native::TestRegistration = #build;
        });
    }
    Ok(quote! { #item const _: () = { #(#builders)* }; })
}

#[proc_macro_attribute]
pub fn before_each(args: TokenStream, item: TokenStream) -> TokenStream {
    hook(args, item, "before_each")
}

#[proc_macro_attribute]
pub fn after_each(args: TokenStream, item: TokenStream) -> TokenStream {
    hook(args, item, "after_each")
}

fn hook(args: TokenStream, item: TokenStream, name: &str) -> TokenStream {
    if !args.is_empty() {
        return syn::Error::new(
            proc_macro2::Span::call_site(),
            "hook attributes take no arguments",
        )
        .into_compile_error()
        .into();
    }
    let mut function = parse_macro_input!(item as ItemFn);
    function.sig.ident = format_ident!("{name}");
    quote!(#function).into()
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
