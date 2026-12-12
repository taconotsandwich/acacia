//! The `Component` derive: the name, enableable and clone declarations, and
//! the entity fields a clone redirects.

use proc_macro2::{Span, TokenStream, TokenTree};
use quote::{ToTokens, quote, quote_spanned};
use syn::{Data, DeriveInput, Field, Fields, LitStr, Member, parse_quote};

/// What a clone does with the component, as `#[component(clone = ...)]`
/// spells it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CloneDeclaration {
    Copy,
    Skip,
    SkipEntity,
    Never,
}

/// What `#[component(...)]` declares on a derived component.
struct ComponentDeclaration {
    name: Option<String>,
    enableable: bool,
    clone: CloneDeclaration,
}

impl ComponentDeclaration {
    fn parse(input: &DeriveInput) -> syn::Result<Self> {
        let mut declaration = Self {
            name: None,
            enableable: false,
            clone: CloneDeclaration::Copy,
        };
        let mut clone_declared = false;
        for attr in input.attrs.iter().filter(|attr| attr.path().is_ident("component")) {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("enableable") {
                    declaration.enableable = true;
                    Ok(())
                } else if meta.path.is_ident("name") {
                    declaration.name = Some(meta.value()?.parse::<LitStr>()?.value());
                    Ok(())
                } else if meta.path.is_ident("clone") {
                    if clone_declared {
                        return Err(meta.error("duplicate `clone` declaration"));
                    }
                    clone_declared = true;
                    let value = meta.value()?.parse::<syn::Ident>()?;
                    declaration.clone = match value.to_string().as_str() {
                        "copy" => CloneDeclaration::Copy,
                        "skip" => CloneDeclaration::Skip,
                        "skip_entity" => CloneDeclaration::SkipEntity,
                        "never" => CloneDeclaration::Never,
                        _ => {
                            return Err(syn::Error::new(
                                value.span(),
                                "unsupported clone behaviour; expected `copy`, `skip`, `skip_entity` or `never`",
                            ));
                        }
                    };
                    Ok(())
                } else {
                    Err(meta.error("unsupported #[component] attribute; expected `enableable`, `name` or `clone`"))
                }
            })?;
        }
        Ok(declaration)
    }
}

pub(crate) fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    let ident = &input.ident;
    let declaration = ComponentDeclaration::parse(input)?;
    let name = declaration.name.unwrap_or_else(|| ident.to_string());
    let entity_fields = entity_fields(input, declaration.clone)?;

    // A generic copy is a component only where it is `Clone`.
    let mut generics = input.generics.clone();
    if declaration.clone == CloneDeclaration::Copy && !input.generics.params.is_empty() {
        let (_, ty_generics, _) = input.generics.split_for_impl();
        generics
            .make_where_clause()
            .predicates
            .push(parse_quote!(#ident #ty_generics: ::core::clone::Clone));
    }
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();

    // Spanned at the type, so a type that is not `Clone` is named in the error.
    let clone_constructor = match (declaration.clone, entity_fields.is_empty()) {
        (CloneDeclaration::Copy, true) => quote_spanned!(ident.span()=> copy),
        (CloneDeclaration::Copy, false) => quote_spanned!(ident.span()=> copy_mapping_entities),
        (CloneDeclaration::Skip, _) => quote!(skip),
        (CloneDeclaration::SkipEntity, _) => quote!(skip_entity),
        (CloneDeclaration::Never, _) => quote!(never),
    };
    let enable_const = declaration
        .enableable
        .then(|| quote! { const ENABLEABLE: bool = true; });
    let capability = declaration.enableable.then(|| {
        quote! {
            impl #impl_generics acacia_ecs::component::EnableableComponent
                for #ident #ty_generics #where_clause {}
        }
    });
    let map_entities = (!entity_fields.is_empty()).then(|| {
        let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
        quote! {
            impl #impl_generics acacia_ecs::component::MapEntities for #ident #ty_generics #where_clause {
                fn map_entities(&mut self, map: &dyn Fn(acacia_ecs::Entity) -> acacia_ecs::Entity) {
                    #(acacia_ecs::component::MapEntities::map_entities(&mut self.#entity_fields, map);)*
                }
            }
        }
    });

    Ok(quote! {
        impl #impl_generics acacia_ecs::component::Component for #ident #ty_generics #where_clause {
            #enable_const

            const CLONE: acacia_ecs::component::ComponentClone<Self> =
                acacia_ecs::component::ComponentClone::#clone_constructor();

            fn name() -> &'static str {
                #name
            }
        }

        #capability

        #map_entities
    })
}

/// The struct fields marked `#[entities]`. A copied component holds no
/// `Entity` in an unmarked field, and only a copied struct marks any.
fn entity_fields(input: &DeriveInput, clone: CloneDeclaration) -> syn::Result<Vec<Member>> {
    let ident = &input.ident;
    let (is_struct, fields): (bool, Vec<(&Field, Member, String)>) = match &input.data {
        Data::Struct(data) => (
            true,
            members(&data.fields)
                .map(|(field, member)| {
                    let place = format!("field `{}`", member.to_token_stream());
                    (field, member, place)
                })
                .collect(),
        ),
        Data::Enum(data) => (
            false,
            data.variants
                .iter()
                .flat_map(|variant| {
                    members(&variant.fields)
                        .map(move |(field, member)| (field, member, format!("variant `{}`", variant.ident)))
                })
                .collect(),
        ),
        Data::Union(_) => (false, Vec::new()),
    };

    let mut marked = Vec::new();
    for (field, member, place) in fields {
        if let Some(mark) = field.attrs.iter().find(|attr| attr.path().is_ident("entities")) {
            mark.meta.require_path_only()?;
            if !is_struct {
                return Err(syn::Error::new_spanned(
                    mark,
                    "#[entities] marks struct fields; an enum component that holds an entity declares \
                     #[component(clone = skip)], #[component(clone = skip_entity)] or #[component(clone = never)]",
                ));
            }
            if clone != CloneDeclaration::Copy {
                return Err(syn::Error::new_spanned(
                    mark,
                    "#[entities] redirects the entities of a copy, and this component is not copied",
                ));
            }
            marked.push(member);
        } else if clone == CloneDeclaration::Copy && names_entity(field.ty.to_token_stream()) {
            let span = field
                .ident
                .as_ref()
                .map_or_else(|| first_span(&field.ty), syn::Ident::span);
            let remedy = if is_struct {
                "Mark the field #[entities] so a clone redirects it, or declare"
            } else {
                "Declare"
            };
            return Err(syn::Error::new(
                span,
                format!(
                    "`{ident}` holds an `Entity` in {place}, so a plain copy would keep pointing at the \
                     original's target. {remedy} #[component(clone = skip)], #[component(clone = skip_entity)] \
                     or #[component(clone = never)]"
                ),
            ));
        }
    }
    Ok(marked)
}

fn members(fields: &Fields) -> impl Iterator<Item = (&Field, Member)> {
    fields.iter().enumerate().map(|(index, field)| {
        let member = field.ident.clone().map_or_else(|| Member::from(index), Member::Named);
        (field, member)
    })
}

fn first_span(tokens: impl ToTokens) -> Span {
    tokens
        .into_token_stream()
        .into_iter()
        .next()
        .map_or_else(Span::call_site, |token| token.span())
}

/// Whether a field type's tokens name `Entity` anywhere, as in
/// `Option<Entity>` or `SmallVec<[Entity; 8]>`. The check is lexical: a
/// nested type that holds an entity is invisible to it, so such a field is
/// marked from what the type is known to hold.
fn names_entity(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|token| match token {
        TokenTree::Ident(ident) => ident == "Entity",
        TokenTree::Group(group) => names_entity(group.stream()),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

#[cfg(test)]
#[path = "tests/component/mod.rs"]
mod tests;
