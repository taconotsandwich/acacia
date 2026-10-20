use crate::editor::{named_argument, Args};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{parse::Parser, Expr, ImplItem};

pub(crate) fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    match registration(attr, &item) {
        Ok(output) => output,
        Err(error) => {
            let error = error.to_compile_error();
            quote!(#error #item)
        }
    }
}

fn registration(attr: TokenStream, item: &TokenStream) -> syn::Result<TokenStream> {
    let mut input: syn::ItemImpl = syn::parse2(item.clone())?;
    if !input.trait_.as_ref().is_some_and(|(_, path, _)| {
        path.segments
            .last()
            .is_some_and(|part| part.ident == "EditorWindow")
    }) {
        return Err(syn::Error::new_spanned(
            &input.self_ty,
            "This attribute belongs on an impl EditorWindow for Type",
        ));
    }
    let syn::Type::Path(path) = input.self_ty.as_ref() else {
        return Err(syn::Error::new_spanned(
            &input.self_ty,
            "A window needs a concrete type",
        ));
    };
    let name = &path.path.segments.last().unwrap().ident;
    let ty = input.self_ty.clone();
    let args = Args::parse_terminated.parse2(attr.clone())?;
    let mut metadata = Args::new();
    let mut fields = None;
    let mut id = None;
    for arg in args {
        match named_argument(&arg) {
            Some((key, Expr::Array(array))) if key == "fields" && fields.is_none() => {
                let mut members = Vec::new();
                for value in &array.elems {
                    let Expr::Path(path) = value else {
                        return Err(syn::Error::new_spanned(
                            value,
                            "Window fields must be named members",
                        ));
                    };
                    let member = path
                        .path
                        .get_ident()
                        .ok_or_else(|| {
                            syn::Error::new_spanned(value, "Window fields must be named members")
                        })?
                        .clone();
                    if members.contains(&member) {
                        return Err(syn::Error::new_spanned(
                            value,
                            "A window field is listed twice",
                        ));
                    }
                    members.push(member);
                }
                fields = Some(members);
            }
            _ => {
                if let Some((key, value)) = named_argument(&arg) {
                    if key == "id" {
                        id = Some(crate::editor::string_value("id", value)?);
                    }
                }
                metadata.push(arg);
            }
        }
    }
    let declaration = if id.is_some() {
        if !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
            return Err(syn::Error::new_spanned(
                &input.generics,
                "Declared editor windows must not be generic",
            ));
        }
        crate::editor_types::window_declaration(metadata, name, &attr)?
    } else {
        if !metadata.is_empty() {
            return Err(syn::Error::new_spanned(
                &attr,
                "A static window declaration needs an id",
            ));
        }
        quote!()
    };
    let update = input.items.iter().find_map(|item| match item {
        ImplItem::Fn(method) if method.sig.ident == "on_update" => Some(method),
        _ => None,
    });
    let updating = update.map_or_else(
        || quote!(false),
        |method| {
            let conditions = method
                .attrs
                .iter()
                .filter(|attr| attr.path().is_ident("cfg"));
            quote!({ let callbacks: &[()] = &[#(#conditions)* ()]; !callbacks.is_empty() })
        },
    );
    if input
        .items
        .iter()
        .any(|item| matches!(item, ImplItem::Const(value) if value.ident == "HAS_UPDATE"))
    {
        return Err(syn::Error::new_spanned(
            input,
            "The window attribute generates HAS_UPDATE",
        ));
    }
    input
        .items
        .push(syn::parse2(quote!(const HAS_UPDATE: bool = #updating;))?);
    if let Some(fields) = fields {
        if input.items.iter().any(|item| matches!(item, ImplItem::Fn(method) if method.sig.ident == "capture_fields" || method.sig.ident == "restore_fields")) {
            return Err(syn::Error::new_spanned(input, "Use fields or custom capture/restore methods, not both"));
        }
        let keys: Vec<_> = fields.iter().map(ToString::to_string).collect();
        input.items.push(syn::parse2(quote! {
            fn capture_fields(&self) -> ::core::result::Result<::acacia_editor_rs::Value, ::std::string::String> {
                let values = [#((#keys.into(), ::acacia_editor_rs::__private::serde_json::to_value(&self.#fields).map_err(|error| error.to_string())?),)*].into_iter().collect();
                Ok(::acacia_editor_rs::Value::Object(values))
            }
        })?);
        input.items.push(syn::parse2(quote! {
            fn restore_fields(&mut self, _fields: &::acacia_editor_rs::Value) -> ::core::result::Result<(), ::std::string::String> {
                #(if let Some(value) = _fields.get(#keys) { self.#fields = ::acacia_editor_rs::__private::serde_json::from_value(value.clone()).map_err(|error| error.to_string())?; })*
                Ok(())
            }
        })?);
    }
    let Some(id) = id else {
        return Ok(quote!(#input));
    };
    Ok(quote! {
        #input #declaration
        impl ::acacia_editor_rs::DeclaredEditorWindow for #ty { const ID: &'static str = #id; }
        const _: () = {
            #[::acacia_script_rs::editor::linkme::distributed_slice(::acacia_editor_rs::__private::EDITOR_WINDOW_FACTORIES)]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
            static FACTORY: ::acacia_editor_rs::__private::WindowFactory = ::acacia_editor_rs::__private::WindowFactory {
                id: #id, plugin: ::core::env!("CARGO_CRATE_NAME"), type_name: ::core::concat!(::core::module_path!(), "::", ::core::stringify!(#ty)),
                has_update: <#ty as ::acacia_editor_rs::EditorWindow>::HAS_UPDATE,
                type_id: ::core::any::TypeId::of::<#ty>,
                create: ::acacia_editor_rs::__private::create_window::<#ty>,
            };
        };
    })
}
