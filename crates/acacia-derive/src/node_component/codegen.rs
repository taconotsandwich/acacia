//! Token emission for `#[derive(NodeComponent)]`.
//!
//! One derive produces the three artifacts a component registration used to
//! hand-write: the `ComponentDescriptor` (ids, field order, field types,
//! display names and attributes), the encoder and the decoder, plus the
//! default-value factory the editor's "add component" path needs.
//!
//! Every leaf conversion goes through `acacia_node::DescriptorField`, so the
//! generated code carries no per-type knowledge: the field's own type decides
//! its `FieldType`, its wire encoding, its missing-key default and its decode
//! diagnostics. A field that occupies several authored keys names a
//! `DescriptorFieldGroup` adapter instead, which decides the same things for
//! the whole key set at once.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::DeriveInput;

use super::attrs::{ContainerAttrs, FieldAttrs};

pub fn emit(input: &DeriveInput, container: &ContainerAttrs, fields: &[FieldAttrs]) -> TokenStream {
    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let descriptor = emit_descriptor(container, fields);
    let decode = emit_decode(container, fields);
    let encode = emit_encode(fields);
    let default_value = emit_default_value(container, fields);

    let key = &container.key;
    let name = &container.name;

    quote! {
        #[automatically_derived]
        impl #impl_generics ::acacia_node::NodeComponent for #ident #ty_generics #where_clause {
            const COMPONENT_NAME: &'static str = #name;
            const DESCRIPTOR_KEY: &'static str = #key;

            fn component_descriptor() -> ::acacia_node::node_component::__derive::desc::ComponentDescriptor {
                #descriptor
            }

            fn decode_component(
                value: &::acacia_node::node_component::__derive::binary::Value,
            ) -> ::core::result::Result<Self, ::acacia_node::NodeError> {
                #decode
            }

            fn encode_component(&self) -> ::acacia_node::node_component::__derive::binary::Value {
                #encode
            }

            fn default_component_value() -> ::acacia_node::node_component::__derive::binary::Value {
                #default_value
            }
        }

        #[automatically_derived]
        impl #impl_generics #ident #ty_generics #where_clause {
            /// The node registration for this component: descriptor, decoder
            /// and — in authoring and test builds — encoder and default factory.
            pub fn node_component_registration() -> ::acacia_node::NodeComponentDescriptor {
                let registration =
                    ::acacia_node::node_component::registration::<Self>();
                #[cfg(any(feature = "authoring", test))]
                let registration =
                    ::acacia_node::node_component::with_authoring_codecs::<Self>(registration);
                registration
            }
        }
    }
}

fn emit_descriptor(container: &ContainerAttrs, fields: &[FieldAttrs]) -> TokenStream {
    let key = &container.key;
    let name = &container.name;
    let display_name = &container.display_name;
    let category = &container.category;
    let classification = &container.classification;
    let dimension = &container.dimension;
    let role = &container.role;
    let icon = container.icon.as_ref().map(|icon| quote!(.with_icon(#icon)));

    let pushes = fields.iter().filter(|field| !field.skip).map(|field| {
        let wire_name = &field.wire_name;
        let display_name = &field.display_name;
        if let Some(group) = &field.group {
            return quote! {
                descriptor.fields.extend(
                    <#group as ::acacia_node::DescriptorFieldGroup>::group_fields(
                        #wire_name,
                        #display_name,
                    ),
                );
            };
        }
        let ty = &field.ty;
        let attributes = field.attributes.iter().map(|attribute| {
            quote! {
                #[cfg(any(feature = "authoring", test))]
                field.attributes.push(
                    ::acacia_node::node_component::__derive::desc::FieldAttribute::marker(#attribute),
                );
            }
        });
        let tooltip = field.tooltip.as_ref().map(|tooltip| {
            quote! {
                #[cfg(any(feature = "authoring", test))]
                field.attributes.push(
                    ::acacia_node::node_component::__derive::desc::FieldAttribute::tooltip(#tooltip),
                );
            }
        });
        quote! {
            {
                #[allow(unused_mut)]
                let mut field = ::acacia_node::node_component::__derive::field_descriptor!(
                    #wire_name,
                    #display_name,
                    <#ty as ::acacia_node::DescriptorField>::descriptor_field_type(),
                );
                #(#attributes)*
                #tooltip
                descriptor.fields.push(field);
            }
        }
    });

    quote! {
        let mut descriptor = ::acacia_node::node_component::__derive::component_descriptor!(
            ::acacia_node::node_component::__derive::desc::DescriptorKey::new(#key)
                .expect("derived descriptor key is well formed"),
            #name,
            #display_name,
            ::acacia_node::node_component::__derive::desc::ComponentCategory::#category,
            ::acacia_node::node_component::__derive::desc::ComponentClassification::#classification(),
            ::acacia_node::node_component::__derive::desc::ComponentDimension::#dimension,
        );
        descriptor.role = ::acacia_node::node_component::__derive::desc::RoleScope::#role;
        #(#pushes)*
        descriptor #icon
    }
}

fn emit_decode(container: &ContainerAttrs, fields: &[FieldAttrs]) -> TokenStream {
    let name = &container.name;
    let bindings = fields.iter().map(|field| {
        let ident = &field.ident;
        let ty = &field.ty;
        let fallback = default_expr(field);
        if field.skip {
            return quote! { #ident: #fallback };
        }
        let wire_name = &field.wire_name;
        if let Some(group) = &field.group {
            return quote! {
                #ident: <#group as ::acacia_node::DescriptorFieldGroup>::decode_group(
                    #name,
                    #wire_name,
                    table,
                )?
            };
        }
        quote! {
            #ident: match table.get(#wire_name) {
                ::core::option::Option::Some(value) => {
                    <#ty as ::acacia_node::DescriptorField>::decode_field(
                        #name,
                        #wire_name,
                        value,
                    )?
                }
                ::core::option::Option::None => #fallback,
            }
        }
    });

    quote! {
        #[allow(unused_variables)]
        let table = ::acacia_node::node_component::expect_table(value, #name)?;
        ::core::result::Result::Ok(Self { #(#bindings,)* })
    }
}

fn emit_encode(fields: &[FieldAttrs]) -> TokenStream {
    let inserts = fields.iter().filter(|field| !field.skip).map(|field| {
        let ident = &field.ident;
        let wire_name = &field.wire_name;
        if let Some(group) = &field.group {
            return quote! {
                <#group as ::acacia_node::DescriptorFieldGroup>::encode_group(
                    &self.#ident,
                    #wire_name,
                    &mut table,
                );
            };
        }
        let ty = &field.ty;
        quote! {
            table.insert(
                ::acacia_node::__private::String::from(#wire_name),
                <#ty as ::acacia_node::DescriptorField>::encode_field(&self.#ident),
            );
        }
    });

    quote! {
        #[allow(unused_mut)]
        let mut table = ::acacia_node::node_component::__derive::binary::Table::new();
        #(#inserts)*
        ::acacia_node::node_component::__derive::binary::Value::Table(table)
    }
}

fn emit_default_value(container: &ContainerAttrs, fields: &[FieldAttrs]) -> TokenStream {
    let name = &container.name;
    let inserts = fields.iter().filter(|field| !field.skip).map(|field| {
        let wire_name = &field.wire_name;
        if let Some(group) = &field.group {
            return quote! {
                ::acacia_node::node_component::encode_group_default::<#group>(
                    #name,
                    #wire_name,
                    &mut table,
                );
            };
        }
        let ty = &field.ty;
        let value = default_expr(field);
        let binding = format_ident!("default_{}", field.ident);
        quote! {
            {
                let #binding: #ty = #value;
                table.insert(
                    ::acacia_node::__private::String::from(#wire_name),
                    <#ty as ::acacia_node::DescriptorField>::encode_field(&#binding),
                );
            }
        }
    });

    quote! {
        #[allow(unused_mut)]
        let mut table = ::acacia_node::node_component::__derive::binary::Table::new();
        #(#inserts)*
        ::acacia_node::node_component::__derive::binary::Value::Table(table)
    }
}

/// The value a field takes when the authored table omits its key: the spelled
/// `default = ...` when present, otherwise the field type's own descriptor
/// default (a skipped field is not authored, so it falls back to `Default`).
fn default_expr(field: &FieldAttrs) -> TokenStream {
    if let Some(default) = &field.default {
        return quote! { #default };
    }
    let ty = &field.ty;
    if field.skip {
        quote! { <#ty as ::core::default::Default>::default() }
    } else {
        quote! { <#ty as ::acacia_node::DescriptorField>::descriptor_default() }
    }
}
