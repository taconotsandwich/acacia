//! The code `#[controls]` emits.

use std::path::{Path, PathBuf};

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};

use crate::Args;
use crate::asset::{Action, Layouts, Map, ValueKind, read_maps};

pub(crate) fn expand(source_file: Option<PathBuf>, args: &Args, item: &syn::ItemStruct) -> syn::Result<TokenStream> {
    if !matches!(item.fields, syn::Fields::Unit) || !item.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            item,
            "#[controls] goes on a unit struct without generics",
        ));
    }
    let asset_error = |message: String| syn::Error::new(args.asset.span(), message);
    let dir = source_file
        .as_deref()
        .and_then(Path::parent)
        .ok_or_else(|| asset_error("#[controls] needs the file it is in, to find the asset".into()))?;
    let mut layouts = Layouts::builtin();
    let mut tracked = Vec::new();
    for layout in &args.layouts {
        let path = dir.join(layout.value());
        let source = read(&path).map_err(|error| syn::Error::new(layout.span(), error))?;
        layouts
            .add(&source)
            .map_err(|error| syn::Error::new(layout.span(), format!("{}: {error}", layout.value())))?;
        tracked.push(path);
    }
    let asset = dir.join(args.asset.value());
    let maps = read_maps(&read(&asset).map_err(asset_error)?, &layouts).map_err(asset_error)?;
    tracked.push(asset);

    let module = ident(&snake_case(&item.ident.to_string()))?;
    let mut constants = Vec::new();
    let mut types = Vec::new();
    for map in &maps {
        let (constant, map_types) = map_items(&module, map)?;
        constants.push(constant);
        types.push(map_types);
    }
    // Rebuild when an input file changes.
    let tracked = tracked
        .iter()
        .filter_map(|path| path.canonicalize().ok())
        .map(|path| path.display().to_string());
    let attrs = &item.attrs;
    let vis = &item.vis;
    let name = &item.ident;
    Ok(quote! {
        #(#attrs)*
        #vis struct #name;

        // A game reads the maps and actions it needs; the rest stay unused.
        #[allow(dead_code)]
        impl #name {
            #(#constants)*
        }

        #[allow(dead_code)]
        #vis mod #module {
            #(#types)*
        }

        const _: &[&[u8]] = &[#(include_bytes!(#tracked)),*];
    })
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

/// The map's constant on the controls struct, and its handle and frame
/// types in the module.
fn map_items(module: &syn::Ident, map: &Map) -> syn::Result<(TokenStream, TokenStream)> {
    let map_type = ident(&map.name)?;
    let constant = ident(&snake_case(&map.name).to_ascii_uppercase())?;
    let fields = map
        .actions
        .iter()
        .map(|action| ident(&snake_case(&action.name)))
        .collect::<syn::Result<Vec<_>>>()?;
    let handles = map.actions.iter().map(|action| handle_type(action.value));
    let ids = map.actions.iter().map(|action| action.id);
    let paths = map.actions.iter().map(|action| format!("{}/{}", map.name, action.name));
    let kinds = map.actions.iter().map(|action| action.value_type.0);
    let value_names = map.actions.iter().map(|action| action.value_type.1.as_str());
    let map_id = map.id;
    let map_name = &map.name;
    let input_api = input_api();
    let constant = quote! {
        pub const #constant: #module::#map_type = #module::#map_type {
            #(#fields: #input_api::input_action_from_generated(#ids, #paths, #kinds, #value_names),)*
        };
    };
    let frame = frame_items(map, &map_type, &fields)?;
    let types = quote! {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct #map_type {
            #(pub #fields: #input_api::InputAction<#handles>,)*
        }

        impl #map_type {
            pub const MAP: #input_api::InputActionMap =
                #input_api::input_action_map_from_generated(#map_id, #map_name);
        }

        #frame
    };
    Ok((constant, types))
}

/// The map's frame at a fixed step: none when an action is untyped.
fn frame_items(map: &Map, map_type: &syn::Ident, fields: &[syn::Ident]) -> syn::Result<TokenStream> {
    if map.actions.iter().any(|action| action.value == ValueKind::Untyped) {
        return Ok(TokenStream::new());
    }
    if let Some(action) = map.actions.iter().find(|action| snake_case(&action.name) == "tick") {
        return Err(syn::Error::new(
            Span::call_site(),
            format!("action {}/{} would hide the frame's tick", map.name, action.name),
        ));
    }
    let frame = format_ident!("{}Frame", map_type);
    let kinds = map.actions.iter().map(|action| frame_type(action.value));
    let reads = map.actions.iter().map(frame_read);
    let map_id = map.id;
    let input_api = input_api();
    Ok(quote! {
        #[derive(Debug, Clone, PartialEq)]
        pub struct #frame {
            pub tick: u32,
            #(pub #fields: #kinds,)*
        }

        impl #input_api::InputMapFrame for #frame {
            const MAP: #input_api::MapId = #input_api::MapId(#map_id);

            fn from_sample(sample: &#input_api::FixedFrameSample) -> Self {
                Self {
                    tick: sample.tick,
                    #(#fields: #reads,)*
                }
            }
        }
    })
}

fn handle_type(value: ValueKind) -> TokenStream {
    match value {
        ValueKind::Button => quote!(bool),
        ValueKind::Axis => quote!(f32),
        ValueKind::Vector2 => quote!([f32; 2]),
        ValueKind::Other | ValueKind::Untyped => {
            let input_api = input_api();
            quote!(#input_api::InputValue)
        }
    }
}

fn frame_type(value: ValueKind) -> TokenStream {
    match value {
        ValueKind::Button => {
            let input_api = input_api();
            quote!(#input_api::InputButtonState)
        }
        other => handle_type(other),
    }
}

fn frame_read(action: &Action) -> TokenStream {
    let id = action.id;
    let input_api = input_api();
    match action.value {
        ValueKind::Button => quote!(sample.action_button(#input_api::ActionId(#id))),
        other => {
            let kind = handle_type(other);
            quote!(sample.action_value::<#kind>(#input_api::ActionId(#id)))
        }
    }
}

/// `acacia_input::__private` as the crate being expanded names it, by the
/// engine's facade rule: `::<facade>::__private::input` in a crate that names
/// the `acacia` facade, `::acacia_input::__private` in any other.
fn input_api() -> TokenStream {
    acacia_macro_paths::private_root("input", "acacia_input")
}

/// `PlayerControls` gives `player_controls`; `HUDMenu` gives `hud_menu`.
fn snake_case(name: &str) -> String {
    let chars = name.chars().collect::<Vec<_>>();
    let mut snake = String::with_capacity(name.len() + 4);
    for (index, &letter) in chars.iter().enumerate() {
        if letter.is_ascii_uppercase() && index > 0 {
            let previous = chars[index - 1];
            let next_is_lower = chars.get(index + 1).is_some_and(char::is_ascii_lowercase);
            if previous.is_ascii_lowercase()
                || previous.is_ascii_digit()
                || (previous.is_ascii_uppercase() && next_is_lower)
            {
                snake.push('_');
            }
        }
        snake.push(letter.to_ascii_lowercase());
    }
    snake
}

/// A Rust identifier for an asset name, raw when the name is a keyword.
fn ident(name: &str) -> syn::Result<syn::Ident> {
    let error = || syn::Error::new(Span::call_site(), format!("{name} is not a Rust identifier"));
    let mut chars = name.chars();
    let valid = chars.next().is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|letter| letter.is_ascii_alphanumeric() || letter == '_');
    if !valid || matches!(name, "self" | "super" | "crate" | "Self") {
        return Err(error());
    }
    // A keyword such as `move` becomes `r#move`.
    Ok(syn::parse_str::<syn::Ident>(name).unwrap_or_else(|_| syn::Ident::new_raw(name, Span::call_site())))
}
