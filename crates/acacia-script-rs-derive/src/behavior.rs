//! `#[behavior_leaves]` and `#[behavior_task_type]`: what a Rust script declares
//! for behavior graphs, as `[Condition]`, `[Task]`, `[Action]` and
//! `[BehaviorTaskType]` do in C#.

use std::collections::HashSet;

use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::{Attribute, Fields, ImplItem, ImplItemFn, ItemImpl, ItemStruct, LitStr, Meta, Path, Token};

use crate::paths::BEHAVIOR_API;
use crate::syn_ext::{expand_keeping_item, reject_generics};

const LEAF_KINDS: [&str; 3] = ["condition", "task", "action"];

const LEAVES_USAGE: &str = "#[behavior_leaves] takes nothing or `tasks(TaskType, ..)`";

/// The identifiers the engine keeps for its own tasks start with this.
const ENGINE_TASK_PREFIX: &str = "acacia.";

pub(crate) fn leaves(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_leaves(attr, item).unwrap_or_else(syn::Error::into_compile_error)
}

fn expand_leaves(attr: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let tasks = task_list(attr)?;
    let mut block: ItemImpl = syn::parse2(item)?;
    if let Some((path, _)) = &block.trait_ {
        return Err(syn::Error::new_spanned(
            path,
            "#[behavior_leaves] goes on an inherent impl, not a trait impl",
        ));
    }
    reject_generics(
        &block.generics,
        "#[behavior_leaves] goes on the impl of a non-generic type",
    )?;
    let mut bound = HashSet::new();
    let mut bindings = Vec::new();
    for item in &mut block.items {
        if let ImplItem::Fn(function) = item
            && let Some((kind, name)) = leaf_mark(function)?
        {
            if !bound.insert((kind, name.value())) {
                return Err(syn::Error::new_spanned(
                    &name,
                    format!("the {kind} `{}` is declared twice", name.value()),
                ));
            }
            let method = syn::Ident::new(kind, proc_macro2::Span::call_site());
            let leaf = &function.sig.ident;
            bindings.push(quote!(table.#method(#name, Self::#leaf);));
        }
    }
    let ty = &block.self_ty;
    Ok(quote! {
        #block

        impl #BEHAVIOR_API::LeafProvider for #ty {
            #[allow(unused_variables)]
            fn bind_leaves(table: &mut #BEHAVIOR_API::LeafTable<Self>) {
                #(#bindings)*
            }

            #[allow(unused_variables)]
            fn register_task_types(registry: &mut #BEHAVIOR_API::BehaviorTaskRegistry) {
                #(registry.register::<#tasks>();)*
            }
        }
    })
}

/// The task types of `tasks(A, B)`, or none for an empty attribute.
fn task_list(attr: TokenStream) -> syn::Result<Vec<Path>> {
    if attr.is_empty() {
        return Ok(Vec::new());
    }
    let meta: Meta = syn::parse2(attr)?;
    match &meta {
        Meta::List(list) if list.path.is_ident("tasks") => Ok(list
            .parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)?
            .into_iter()
            .collect()),
        _ => Err(syn::Error::new_spanned(&meta, LEAVES_USAGE)),
    }
}

/// Takes the leaf attribute off `function`, and gives the kind and the name it
/// binds under; the function's own name when the attribute has none.
fn leaf_mark(function: &mut ImplItemFn) -> syn::Result<Option<(&'static str, LitStr)>> {
    let mut mark = None;
    for attribute in &function.attrs {
        let Some(kind) = LEAF_KINDS.into_iter().find(|kind| attribute.path().is_ident(kind)) else {
            continue;
        };
        if mark.is_some() {
            return Err(syn::Error::new_spanned(
                attribute,
                "a leaf is one of a condition, a task and an action",
            ));
        }
        let name = match &attribute.meta {
            Meta::Path(_) => LitStr::new(&function.sig.ident.unraw().to_string(), function.sig.ident.span()),
            _ => {
                let name: LitStr = attribute.parse_args()?;
                if name.value().trim().is_empty() {
                    return Err(syn::Error::new_spanned(&name, "a leaf needs a name"));
                }
                name
            }
        };
        mark = Some((kind, name));
    }
    if mark.is_some() {
        function
            .attrs
            .retain(|attribute| !LEAF_KINDS.iter().any(|kind| attribute.path().is_ident(kind)));
    }
    Ok(mark)
}

pub(crate) fn task_type(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_keeping_item(&item, || expand_task_type(attr, item.clone()))
}

fn expand_task_type(attr: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let id: LitStr = syn::parse2(attr)?;
    check_id(&id)?;
    let mut task: ItemStruct = syn::parse2(item)?;
    reject_generics(&task.generics, "#[behavior_task_type] goes on a non-generic struct")?;
    let mut declared = Vec::new();
    let mut read = Vec::new();
    if let Fields::Named(fields) = &mut task.fields {
        for field in &mut fields.named {
            let Some(mark) = field_mark(&mut field.attrs)? else {
                continue;
            };
            let Some(ident) = &field.ident else {
                continue;
            };
            let name = ident.unraw().to_string();
            let required = mark.required;
            if mark.choice {
                declared.push(quote!(#BEHAVIOR_API::choice_field(&unset.#ident, #name, #required)));
                read.push(quote!(task.#ident = #BEHAVIOR_API::read_choice(reader, #name);));
            } else {
                declared.push(quote!(#BEHAVIOR_API::BehaviorTaskValue::field(&unset.#ident, #name, #required)));
                read.push(quote!(task.#ident = #BEHAVIOR_API::BehaviorTaskValue::read(reader, #name);));
            }
        }
    }
    let ident = &task.ident;
    Ok(quote! {
        #task

        impl #BEHAVIOR_API::DeclaredBehaviorTask for #ident {
            #[allow(unused_variables, unused_mut)]
            fn task_type() -> #BEHAVIOR_API::BehaviorTaskType {
                let unset = <Self as ::core::default::Default>::default();
                #BEHAVIOR_API::BehaviorTaskType::declare::<Self>(
                    #id,
                    ::std::vec![#(#declared),*],
                    |reader| {
                        let mut task = <Self as ::core::default::Default>::default();
                        #(#read)*
                        task
                    },
                )
            }
        }
    })
}

fn check_id(id: &LitStr) -> syn::Result<()> {
    let text = id.value();
    let valid = !text.is_empty()
        && !text.starts_with(['.', '-'])
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'));
    if !valid {
        return Err(syn::Error::new_spanned(
            id,
            "a task type identifier is ASCII letters, digits, `_`, `.` and `-`, and starts with neither `.` nor `-`",
        ));
    }
    if text.starts_with(ENGINE_TASK_PREFIX) {
        return Err(syn::Error::new_spanned(
            id,
            "task type identifiers that start with `acacia.` are the engine's own",
        ));
    }
    Ok(())
}

#[derive(Default)]
struct FieldMark {
    required: bool,
    choice: bool,
}

/// Takes `#[field]` off a struct field, and gives what it says.
fn field_mark(attributes: &mut Vec<Attribute>) -> syn::Result<Option<FieldMark>> {
    let Some(index) = attributes
        .iter()
        .position(|attribute| attribute.path().is_ident("field"))
    else {
        return Ok(None);
    };
    let attribute = attributes.remove(index);
    let mut mark = FieldMark::default();
    if !matches!(attribute.meta, Meta::Path(_)) {
        for word in attribute.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)? {
            if word.is_ident("required") {
                mark.required = true;
            } else if word.is_ident("choice") {
                mark.choice = true;
            } else {
                return Err(syn::Error::new_spanned(
                    word,
                    "a task's #[field] takes `required` and `choice`",
                ));
            }
        }
    }
    Ok(Some(mark))
}

#[cfg(test)]
#[path = "tests/behavior.rs"]
mod tests;
