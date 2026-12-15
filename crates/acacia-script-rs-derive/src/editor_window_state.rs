use quote::{quote, quote_spanned};
use syn::ImplItem;

/// The capture and restore of the window fields `fields` names: one value tree with a
/// key per field, read Strict, so a stored key no field claims fails the restore.
pub(crate) fn window_fields(input: &mut syn::ItemImpl, fields: Vec<syn::Ident>) -> syn::Result<()> {
    if input.items.iter().any(|item| matches!(item, ImplItem::Fn(method) if method.sig.ident == "capture_fields" || method.sig.ident == "restore_fields")) {
        return Err(syn::Error::new_spanned(input, "Use fields or custom capture/restore methods, not both"));
    }
    let names: Vec<_> = fields.iter().map(ToString::to_string).collect();
    let writes = fields.iter().zip(&names).map(|(field, name)| {
        quote_spanned! {field.span()=>
            __acacia_writer.field(__acacia_table, #name, &mut self.#field)?;
        }
    });
    let reads = fields.iter().zip(&names).map(|(field, name)| {
        quote_spanned! {field.span()=>
            __acacia_reader.field(__acacia_table, __acacia_found, #name, &[], &mut __acacia_window.#field)?;
        }
    });
    input.items.push(syn::parse2(quote! {
        fn capture_fields(
            &mut self,
        ) -> ::core::result::Result<
            ::std::vec::Vec<u8>,
            ::std::boxed::Box<dyn ::std::error::Error + ::core::marker::Send + ::core::marker::Sync>,
        > {
            ::acacia_editor_rs::__private::capture_window(|__acacia_writer, __acacia_table| {
                #(#writes)*
                ::core::result::Result::Ok(())
            })
            .map_err(::core::convert::Into::into)
        }
    })?);
    input.items.push(syn::parse2(quote! {
        fn restore_fields(
            &mut self,
            bytes: &[u8],
        ) -> ::core::result::Result<
            (),
            ::std::boxed::Box<dyn ::std::error::Error + ::core::marker::Send + ::core::marker::Sync>,
        > {
            ::acacia_editor_rs::__private::restore_window(
                self,
                bytes,
                &[#(#names),*],
                |__acacia_window, __acacia_reader, __acacia_table, __acacia_found| {
                    #(#reads)*
                    ::core::result::Result::Ok(())
                },
            )
            .map_err(::core::convert::Into::into)
        }
    })?);
    Ok(())
}
