use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{ImplItem, Member, parse_quote};

pub(crate) fn window_fields(input: &mut syn::ItemImpl, fields: Vec<syn::Ident>) -> syn::Result<()> {
    if input.items.iter().any(|item| matches!(item, ImplItem::Fn(method) if method.sig.ident == "capture_fields" || method.sig.ident == "restore_fields")) {
        return Err(syn::Error::new_spanned(input, "Use fields or custom capture/restore methods, not both"));
    }
    let names: Vec<_> = fields.iter().map(ToString::to_string).collect();
    let temporary: Vec<_> = fields
        .iter()
        .map(|field| format_ident!("restored_{field}"))
        .collect();
    input.items.push(syn::parse2(quote! {
        fn capture_fields(&self) -> ::core::result::Result<::std::vec::Vec<u8>, ::std::string::String> {
            #[allow(unused_mut)]
            let mut writer = ::acacia_editor_rs::__private::WindowFieldsWriter::default();
            #(writer.field(#names, &self.#fields)?;)*
            writer.finish()
        }
    })?);
    input.items.push(syn::parse2(quote! {
        fn restore_fields(&mut self, bytes: &[u8]) -> ::core::result::Result<(), ::std::string::String> {
            let reader = ::acacia_editor_rs::__private::WindowFieldsReader::new(bytes)?;
            #(let #temporary = reader.field(#names)?;)*
            #(if let Some(value) = #temporary { self.#fields = value; })*
            let _ = reader;
            Ok(())
        }
    })?);
    Ok(())
}

pub(crate) fn serializable(attr: TokenStream, item: TokenStream) -> TokenStream {
    let result = (|| {
        if !attr.is_empty() {
            return Err(syn::Error::new_spanned(
                attr,
                "editor_serializable takes no arguments",
            ));
        }
        let input: syn::DeriveInput = syn::parse2(item.clone())?;
        let name = &input.ident;
        let mut generics = input.generics.clone();
        let (encode, decode) = match &input.data {
            syn::Data::Struct(data) => {
                for field in &data.fields {
                    let ty = &field.ty;
                    generics
                        .make_where_clause()
                        .predicates
                        .push(parse_quote!(#ty: ::acacia_editor_rs::WindowStateValue));
                }
                let members = members(&data.fields);
                let keys: Vec<_> = members
                    .iter()
                    .map(|member| quote!(#member).to_string())
                    .collect();
                (
                    quote! { let mut writer = ::acacia_editor_rs::__private::WindowFieldsWriter::default(); #(writer.field(#keys, &self.#members)?;)* writer.finish() },
                    quote! { let reader = ::acacia_editor_rs::__private::WindowFieldsReader::new(bytes)?; let mut value = Self::default(); #(if let Some(field) = reader.field(#keys)? { value.#members = field; })* let _ = reader; Ok(value) },
                )
            }
            syn::Data::Enum(data) => {
                let mut encoders = vec![];
                let mut decoders = vec![];
                for variant in &data.variants {
                    let ident = &variant.ident;
                    let tag = ident.to_string();
                    let members = members(&variant.fields);
                    let names: Vec<_> = members
                        .iter()
                        .enumerate()
                        .map(|(index, _)| format_ident!("member_{index}"))
                        .collect();
                    let keys: Vec<_> = members
                        .iter()
                        .map(|member| quote!(#member).to_string())
                        .collect();
                    for field in &variant.fields {
                        let ty = &field.ty;
                        generics
                            .make_where_clause()
                            .predicates
                            .push(parse_quote!(#ty: ::acacia_editor_rs::WindowStateValue));
                    }
                    let pattern = match &variant.fields {
                        syn::Fields::Named(_) => quote!(Self::#ident { #(#members: #names),* }),
                        syn::Fields::Unnamed(_) => quote!(Self::#ident(#(#names),*)),
                        syn::Fields::Unit => quote!(Self::#ident),
                    };
                    encoders.push(quote! { #pattern => { writer.field("$variant", &#tag.to_owned())?; #(writer.field(#keys, #names)?;)* } });
                    decoders.push(quote! { #tag => { #(let #names = reader.required(#keys)?;)* Ok(#pattern) } });
                }
                (
                    quote! { let mut writer = ::acacia_editor_rs::__private::WindowFieldsWriter::default(); match self { #(#encoders),* } writer.finish() },
                    quote! { let reader = ::acacia_editor_rs::__private::WindowFieldsReader::new(bytes)?; match reader.required::<::std::string::String>("$variant")?.as_str() { #(#decoders),*, _ => Err("Unknown saved state enum variant".into()) } },
                )
            }
            syn::Data::Union(_) => {
                return Err(syn::Error::new_spanned(
                    &input,
                    "Unions cannot be editor window state",
                ));
            }
        };
        if matches!(input.data, syn::Data::Struct(_)) {
            generics
                .make_where_clause()
                .predicates
                .push(parse_quote!(Self: ::core::default::Default));
        }
        let (impl_generics, ty_generics, clause) = generics.split_for_impl();
        Ok(quote! {
            #item
            impl #impl_generics ::acacia_editor_rs::WindowStateValue for #name #ty_generics #clause {
                fn state_schema() -> ::std::string::String { ::core::concat!(::core::module_path!(), "::", ::core::stringify!(#name)).into() }
                fn encode_state(&self) -> ::core::result::Result<::std::vec::Vec<u8>, ::std::string::String> { #encode }
                fn decode_state(bytes: &[u8]) -> ::core::result::Result<Self, ::std::string::String> { #decode }
            }
        })
    })();
    result.unwrap_or_else(|error: syn::Error| {
        let error = error.to_compile_error();
        quote!(#error #item)
    })
}

fn members(fields: &syn::Fields) -> Vec<Member> {
    fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            field
                .ident
                .clone()
                .map(Member::Named)
                .unwrap_or_else(|| Member::Unnamed(syn::Index::from(index)))
        })
        .collect()
}
